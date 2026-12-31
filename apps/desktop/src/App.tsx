import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  bridge,
  CLEANUP_PHRASE,
  CUSTOM_PROFILE,
  WINDOWS_PROFILE,
  downloadPhrase,
  isLive,
  type BootSource,
  type HostBootPlan,
  type HostBootState,
  type ImageStatus,
  type Inventory,
  type Profile,
  type ProgressEvent,
  type SavedReport,
  type SignatureVerification,
  type VmEvidence,
} from "./bridge";
import {
  clampDone,
  formatBytes,
  formatDuration,
  pickIsoUpdate,
  resolveSettledDigest,
  shouldPollImageStatus,
  STALL_TIMEOUT_MS,
  updateSpeedSample,
  type IsoSelection,
  type SpeedSample,
} from "./progress";
import "./style.css";

const views = [
  "overview",
  "boot once",
  "delivery",
  "vm evidence",
  "catalog",
  "planner",
  "reports",
  "diagnostics",
] as const;
type View = (typeof views)[number];

const viewLabels: Record<View, string> = {
  overview: "Overview",
  "boot once": "Boot once",
  delivery: "Delivery",
  "vm evidence": "VM Evidence",
  catalog: "Catalog",
  planner: "Planner",
  reports: "Reports",
  diagnostics: "Diagnostics",
};

const commands = [
  "cargo run -p nousb -- tui",
  "cargo run -p nousb -- system inspect",
  "cargo run -p nousb -- vm doctor",
  "cargo run -p nousb -- vm qemu bootstrap-runtime \"ASSEMBLE PROJECT-LOCAL QEMU RUNTIME\"",
  "cargo run -p nousb -- vm qemu rehearse-current-os-one-shot \"RUN DISPOSABLE CURRENT OS UEFI ONE-SHOT MATRIX\"",
  "cargo run -p nousb -- vm qemu rehearse-current-os-one-shot \"RUN DISPOSABLE CURRENT OS UEFI ONE-SHOT MATRIX\" linux-grub-reboot",
  "cargo run -p nousb -- vm qemu rehearse-secure-boot \"RUN DISPOSABLE SECURE BOOT REHEARSAL\"",
  "cargo run -p nousb -- image verify-signature ubuntu-24.04-server",
  "cargo run -p nousb -- image status ubuntu-24.04-desktop",
  "cargo run -p nousb -- boot plan ubuntu-24.04-desktop",
  "cargo run -p nousb -- boot plan custom --iso <linux-live.iso> --sha256 <hex>",
  "cargo run -p nousb -- boot plan windows-11 --iso <windows.iso>",
  "cargo run -p nousb -- --interrupt-after 2 simulate boot-once ubuntu-24.04-desktop",
  "cargo run -p nousb -- reports recover <plan-id>",
  "cargo run -p nousb -- journal migrate",
];

/** Loads one bridge call, keeping prior data only while refreshing the exact same request. */
function useBridge<T>(load: () => Promise<T>, deps: unknown[] = []) {
  // A response belongs to the inputs and refresh that started it.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const request = useCallback(load, deps);
  const [revision, setRevision] = useState(0);
  const [result, setResult] = useState<{
    request: () => Promise<T>;
    revision: number;
    data: T | null;
    error: string | null;
  } | null>(null);
  const refresh = useCallback(() => setRevision((value) => value + 1), []);
  useEffect(() => {
    let active = true;
    request()
      .then((data) => {
        if (active) setResult({ request, revision, data, error: null });
      })
      .catch((reason: unknown) => {
        if (active) setResult((prev) => ({
          request,
          revision,
          data: prev?.request === request ? prev.data : null,
          error: String(reason),
        }));
      });
    return () => {
      active = false;
    };
  }, [request, revision]);
  const sameRequest = result?.request === request;
  const loading = !sameRequest || result.revision !== revision;
  return {
    data: sameRequest ? result.data : null,
    error: sameRequest ? result.error : null,
    loading,
    refresh,
  };
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return (
    tag === "INPUT" ||
    tag === "TEXTAREA" ||
    tag === "SELECT" ||
    target.isContentEditable
  );
}

function App() {
  const [view, setView] = useState<View>("overview");
  const live = isLive();

  const selectView = useCallback((next: View) => {
    setView(next);
    window.scrollTo({ top: 0, behavior: "auto" });
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      if (isEditableTarget(event.target)) return;
      const index = Number(event.key) - 1;
      if (Number.isInteger(index) && index >= 0 && index < views.length && event.key >= "1" && event.key <= "9") {
        selectView(views[index]);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectView]);

  return (
    <main>
      <header>
        <div>
          <p className="eyebrow">NoUSB OS Switcher</p>
          <h1>Safe installer staging, preflight planning, and recovery rehearsal</h1>
        </div>
        <div className="statusbar" aria-label="Safety status">
          <span className="pill">Boot changes need a real-boot build + typed phrase</span>
          <span className="pill">{live ? "Live: desktop bridge" : "Preview: static data"}</span>
          <span className="pill">Diagnostics redacted</span>
        </div>
      </header>

      <div className="layout">
        <nav aria-label="Views">
          {views.map((item, index) => (
            <button
              type="button"
              className="navbutton"
              key={item}
              aria-current={view === item ? "page" : undefined}
              onClick={() => selectView(item)}
            >
              <span>{viewLabels[item]}</span>
              <span className="navkey" aria-hidden="true">{index + 1}</span>
            </button>
          ))}
        </nav>

        <div className="content">
          {view === "overview" && <Overview />}
          {view === "boot once" && <BootOnce />}
          {view === "delivery" && <Delivery />}
          {view === "vm evidence" && <Evidence />}
          {view === "catalog" && <Catalog />}
          {view === "planner" && <Planner />}
          {view === "reports" && <Reports />}
          {view === "diagnostics" && <Diagnostics />}
        </div>
      </div>
    </main>
  );
}

function Spinner({ label }: { label?: string }) {
  return (
    <span className="spinner-wrap" role="status" aria-live="polite">
      <span className="spinner" aria-hidden="true" />
      {label ? <span>{label}</span> : null}
    </span>
  );
}

/** Tracks smoothed throughput, stall decay, and elapsed time via effects (React 19 render-pure). */
function useSpeedTracker(event: ProgressEvent | null, active: boolean) {
  const sampleRef = useRef<SpeedSample | null>(null);
  const runStartRef = useRef<number | null>(null);
  const [metrics, setMetrics] = useState<{
    elapsedSec: number;
    speedBps: number | null;
    etaSec: number | null;
  }>({ elapsedSec: 0, speedBps: null, etaSec: null });

  useEffect(() => {
    if (!active) {
      runStartRef.current = null;
      sampleRef.current = null;
      setMetrics({ elapsedSec: 0, speedBps: null, etaSec: null });
      return;
    }
    if (runStartRef.current === null) {
      runStartRef.current = Date.now();
    }
    const tick = () => {
      const now = Date.now();
      const elapsedSec = runStartRef.current !== null ? (now - runStartRef.current) / 1000 : 0;
      setMetrics((prev) => {
        const sample = sampleRef.current;
        if (sample && sample.rate > 0 && now - sample.lastAdvanceAt >= STALL_TIMEOUT_MS) {
          sampleRef.current = { ...sample, rate: 0 };
          return { elapsedSec, speedBps: null, etaSec: null };
        }
        return { ...prev, elapsedSec };
      });
    };
    tick();
    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  }, [active]);

  useEffect(() => {
    if (!active || !event || event.done === null || event.total === null || event.total <= 0) {
      return;
    }
    const updated = updateSpeedSample(
      sampleRef.current,
      { phase: event.phase, step: event.step, done: clampDone(event.done, event.total), total: event.total },
      Date.now(),
    );
    sampleRef.current = updated.sample;
    setMetrics((prev) => ({
      elapsedSec: prev.elapsedSec,
      speedBps: updated.speedBps,
      etaSec: updated.etaSec,
    }));
  }, [active, event]);

  return metrics;
}

function ProgressCard({
  event,
  active,
  countItems = false,
  caution,
}: {
  event: ProgressEvent;
  active: boolean;
  countItems?: boolean;
  caution?: string;
}) {
  const { elapsedSec, speedBps, etaSec } = useSpeedTracker(event, active);
  const hasBytes = event.done !== null && event.total !== null && event.total > 0;
  const total = event.total ?? 0;
  const done = hasBytes ? clampDone(event.done ?? 0, total) : 0;
  const percent = hasBytes ? Math.min(100, Math.round((done / total) * 100)) : null;

  const parts: string[] = [];
  if (event.step !== null && event.total_steps !== null && event.total_steps > 0) {
    parts.push(`Step ${event.step} of ${event.total_steps}`);
  }
  if (hasBytes) {
    parts.push(
      countItems
        ? `${done} of ${total} (${percent}%)`
        : `${formatBytes(done)} of ${formatBytes(total)} (${percent}%)`,
    );
  }
  if (!countItems && speedBps !== null && percent !== null && percent < 100) {
    parts.push(`${formatBytes(speedBps)}/s`);
  }
  if (!countItems && etaSec !== null && etaSec >= 1 && percent !== null && percent < 100) {
    parts.push(`ETA ${formatDuration(etaSec)}`);
  }
  if (active && elapsedSec >= 1) {
    parts.push(`Elapsed ${formatDuration(elapsedSec)}`);
  }

  const announcement = `${event.step !== null && event.total_steps ? `Step ${event.step} of ${event.total_steps}: ` : ""}${event.phase === "done" ? event.label : event.phase.replaceAll("_", " ")}`;

  return (
    <div className="progress-card">
      <span className="sr-only" aria-live="polite">{announcement}</span>
      <div className="progress-head">
        <span className="progress-label">
          {active && event.phase !== "done" ? <span className="spinner" aria-hidden="true" /> : null}
          {event.label}
        </span>
        {percent !== null ? <span className="progress-pct">{percent}%</span> : null}
      </div>
      {hasBytes ? (
        <progress className="progress-bar" value={done} max={total} aria-label={event.label} />
      ) : (
        <div
          className="progress-bar progress-bar-indeterminate"
          role="progressbar"
          aria-label={event.label}
        />
      )}
      {parts.length > 0 ? <p className="progress-meta">{parts.join(" · ")}</p> : null}
      {caution ? <p className="progress-caution">{caution}</p> : null}
    </div>
  );
}

function Overview() {
  const { data, error, loading, refresh } = useBridge<Inventory>(bridge.inventory);
  if (!data) {
    return (
      <section>
        <SectionHead
          title="System Summary"
          detail={error ?? "Inspecting the host read-only…"}
          loading={loading}
        />
        {error ? (
          <p className="action-row">
            <button type="button" className="copy" disabled={!isLive()} onClick={refresh}>Retry</button>
          </p>
        ) : (
          <p className="loading-row"><Spinner label="Collecting firmware, memory, and boot hints…" /></p>
        )}
        <div className="grid">
          <Panel title="Guided TUI" text="Run nousb tui for profile selection, feasibility checks, verified acquisition, staging, and plan previews." />
          <Panel title="Read-only inspection" text="Firmware, Secure Boot, encryption, ESP, boot managers, and firmware boot entries; unknowns stay explicit." />
          <Panel title="Local State" text="Verified images, staging bundles, reports, the SQLite journal, and disposable VM evidence stay under .nousb/." />
        </div>
      </section>
    );
  }
  const hints = data.boot_hints;
  return (
    <section>
      <SectionHead title="System Summary" detail={`Collected read-only by ${data.adapter}.`} loading={loading} />
      <div className="table-wrap">
        <table>
          <tbody>
            <Row name="OS" value={data.os_name} />
            <Row name="Firmware" value={data.firmware} />
            <Row name="Secure Boot" value={data.secure_boot} />
            <Row name="Encryption" value={data.encryption} />
            <Row name="Memory" value={data.memory_total_mb === null ? "unknown" : `${data.memory_total_mb} MiB`} />
            <Row name="ESP" value={tri(hints.esp_present) + (hints.esp_location ? ` (${hints.esp_location})` : "")} />
            <Row name="Boot managers" value={hints.boot_managers.join(", ") || "unknown"} />
            <Row
              name="Firmware BootOrder"
              value={hints.firmware_boot_order && hints.firmware_boot_order.length > 0
                ? hints.firmware_boot_order.join(", ")
                : hints.firmware_boot_order ? "none" : "unknown"}
            />
            <Row
              name="Network boot entries"
              value={hints.network_boot_entries === null
                ? "unknown"
                : `${hints.network_boot_entries} (HTTP: ${hints.http_boot_entries ?? "unknown"})`}
            />
          </tbody>
        </table>
      </div>
      {hints.unknowns.length > 0 && (
        <ul className="steps">
          {hints.unknowns.map((unknown, index) => (
            <li key={`${index}-${unknown}`}><strong>unknown</strong><span>{unknown}</span></li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Returns `value` once it has stopped changing for `delay` ms, so typing does not re-plan per key. */
function useDebounced<T>(value: T, delay = 500): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), delay);
    return () => clearTimeout(timer);
  }, [value, delay]);
  return settled;
}

function ConfirmationField({
  expected,
  action,
  value,
  disabled,
  onChange,
}: {
  expected: string;
  action: string;
  value: string;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  const hintId = useId();
  const mismatch = value.length > 0 && value !== expected;
  return (
    <span className="confirm-field">
      <label>
        Type <code>{expected}</code> {action}{" "}
        <input
          value={value}
          disabled={disabled}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          aria-invalid={mismatch}
          aria-describedby={mismatch ? hintId : undefined}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      <span id={hintId} className="confirmation-feedback" aria-live="polite">
        {mismatch ? "The phrase must match exactly, including capitalization and spaces." : ""}
      </span>
    </span>
  );
}

/** Download state of a pinned image, with smooth byte & SHA-256 progress and typed-phrase download control. */
function ImagePanel({
  profile,
  onChanged,
  onStatusLoaded,
}: {
  profile: string;
  onChanged: () => void;
  onStatusLoaded?: (profile: string, present: boolean) => void;
}) {
  const status = useBridge<ImageStatus>(() => bridge.imageStatus(profile), [profile]);
  const [phrase, setPhrase] = useState("");
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const mountedRef = useRef(true);
  const wasDownloadingRef = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const remoteDownloading = Boolean(status.data?.downloading);
  const active = busy || remoteDownloading;

  useEffect(() => {
    if (status.data) {
      onStatusLoaded?.(profile, status.data.present);
    }
  }, [profile, status.data, onStatusLoaded]);

  useEffect(() => {
    if (wasDownloadingRef.current && status.data && !status.data.downloading && !busy) {
      onChanged();
    }
    if (status.data) {
      wasDownloadingRef.current = status.data.downloading;
    }
  }, [status.data, busy, onChanged]);

  // Poll only while an external download is active; useBridge retains status.data on transient errors.
  useEffect(() => {
    if (!shouldPollImageStatus(active, busy)) return;
    const timer = setInterval(status.refresh, 2000);
    return () => clearInterval(timer);
  }, [active, busy, status.refresh]);

  const data = status.data;
  if (!data) {
    return (
      <div className="inline-status">
        {status.error ? (
          <p className="error-text">
            {status.error}{" "}
            <button type="button" className="copy" disabled={!isLive()} onClick={status.refresh}>Retry</button>
          </p>
        ) : (
          <p className="muted"><Spinner label="Checking the local image…" /></p>
        )}
      </div>
    );
  }

  const start = () => {
    setBusy(true);
    setMessage(null);
    setProgress({
      phase: "downloading",
      label: `Connecting for ${profile}…`,
      done: data.partial_bytes,
      total: data.size_bytes,
      step: 1,
      total_steps: 2,
    });
    bridge
      .imageDownload(profile, phrase, (event) => {
        if (mountedRef.current) setProgress(event);
      })
      .then(() => {
        if (mountedRef.current) {
          setMessage("Downloaded and verified against the pinned size and SHA-256.");
        }
      })
      .catch((reason: unknown) => {
        if (mountedRef.current) setMessage(String(reason));
      })
      .finally(() => {
        if (!mountedRef.current) return;
        setBusy(false);
        setProgress(null);
        setPhrase("");
        status.refresh();
        onChanged();
      });
  };

  const liveDone = busy && progress?.done !== null && progress?.done !== undefined
    ? progress.done
    : data.partial_bytes;
  const state = data.present
    ? "downloaded and verified"
    : active
      ? (busy && progress?.phase === "verifying") || liveDone >= data.size_bytes
        ? "verifying SHA-256…"
        : busy && progress?.phase === "syncing"
          ? "flushing to disk…"
          : `downloading: ${formatBytes(liveDone)} of ${formatBytes(data.size_bytes)}`
      : data.partial_bytes > 0
        ? `partial: ${formatBytes(data.partial_bytes)} of ${formatBytes(data.size_bytes)} (download resumes)`
        : "not downloaded";

  const pollProgress: ProgressEvent | null = !busy && remoteDownloading
    ? data.partial_bytes >= data.size_bytes
      ? {
          phase: "verifying",
          label: "Finalizing & verifying SHA-256 (can take several seconds)…",
          done: null,
          total: null,
          step: 2,
          total_steps: 2,
        }
      : {
          phase: "downloading",
          label: `Downloading ${profile} (another session)…`,
          done: data.partial_bytes,
          total: data.size_bytes,
          step: 1,
          total_steps: 2,
        }
    : null;

  const activeProgress = busy ? progress : pollProgress;

  return (
    <div className="image-panel">
      <div className="table-wrap">
        <table>
          <tbody>
            <Row name="Official image" value={`${state} (${formatBytes(data.size_bytes)})`} />
            <Row name="Location" value={data.path} />
          </tbody>
        </table>
      </div>
      {status.error ? (
        <p className="error-text">
          Status poll error: {status.error}{" "}
          <button type="button" className="copy" onClick={status.refresh}>Retry</button>
        </p>
      ) : null}
      {activeProgress ? <ProgressCard event={activeProgress} active={active} /> : null}
      {message && <p className="muted" aria-live="polite">{message}</p>}
      {!data.present && (
        <p className="action-row">
          <ConfirmationField
            expected={downloadPhrase(profile)}
            action="to download"
            value={phrase}
            disabled={active}
            onChange={setPhrase}
          />
          <button
            type="button"
            className="copy primary"
            disabled={!isLive() || active || phrase !== downloadPhrase(profile)}
            onClick={start}
          >
            {active ? "Downloading…" : data.partial_bytes > 0 ? "Resume download" : "Download and verify"}
          </button>
        </p>
      )}
    </div>
  );
}

function BootOnce() {
  const [profile, setProfile] = useState("ubuntu-24.04-desktop");
  const [restartNow, setRestartNow] = useState(true);
  const [stagingRoot, setStagingRoot] = useState("");
  const [isoSelections, setIsoSelections] = useState<Record<string, IsoSelection>>({});
  const [imagePresent, setImagePresent] = useState<Record<string, boolean>>({});
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const [bootPhrase, setBootPhrase] = useState("");
  const [cleanupPhrase, setCleanupPhrase] = useState("");
  const [restartConfirmation, setRestartConfirmation] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const mountedRef = useRef(true);
  const pickRequestRef = useRef(0);
  const activeProfileRef = useRef(profile);
  activeProfileRef.current = profile;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const custom = profile === CUSTOM_PROFILE;
  const windows = profile === WINDOWS_PROFILE;
  const localIso = custom || windows;
  const iso = isoSelections[profile]?.iso ?? "";
  const sha256 = isoSelections[profile]?.sha256 ?? "";
  const root = useDebounced(stagingRoot.trim());
  const rawDigest = localIso ? sha256.trim() : "";
  const digestInput = useMemo(() => ({ profile, value: rawDigest }), [profile, rawDigest]);
  const debouncedDigest = useDebounced(digestInput);
  const activeDigest = resolveSettledDigest(debouncedDigest, profile, localIso);

  const source: BootSource = {
    stagingRoot: root || undefined,
    iso: iso || undefined,
    sha256: activeDigest || undefined,
  };
  const plan = useBridge<HostBootPlan>(
    () => bridge.hostBootPlan(profile, source),
    [profile, root, iso, localIso, activeDigest],
  );
  const status = useBridge<HostBootState | null>(bridge.hostBootStatus);

  const pending = Boolean(status.data && ["preparing", "armed", "failed"].includes(status.data.phase));
  const preparingRemotely = !busy && status.data?.phase === "preparing";

  // Poll state.json while arm/cleanup runs (or when reloaded mid-prepare).
  useEffect(() => {
    if (!busy && !preparingRemotely) return;
    const timer = setInterval(status.refresh, 2000);
    return () => clearInterval(timer);
  }, [busy, preparingRemotely, status.refresh]);

  // Reset confirmation inputs when recorded transaction identity or phase changes.
  const statusKey = `${status.data?.plan_id ?? ""}:${status.data?.phase ?? ""}`;
  useEffect(() => {
    setCleanupPhrase("");
    setRestartConfirmation("");
  }, [statusKey]);

  const handleImageLoaded = useCallback((target: string, present: boolean) => {
    setImagePresent((prev) => (prev[target] === present ? prev : { ...prev, [target]: present }));
  }, []);

  async function pickIso(target: string) {
    const requestId = ++pickRequestRef.current;
    setPicking(true);
    setMessage(null);
    try {
      const path = await bridge.pickIso();
      if (!mountedRef.current) return;
      if (path !== null) {
        setIsoSelections((previous) => pickIsoUpdate(previous, target, path).next);
        if (activeProfileRef.current === target) {
          setBootPhrase("");
        }
      }
    } catch (reason) {
      if (mountedRef.current && activeProfileRef.current === target) {
        setMessage(String(reason));
      }
    } finally {
      if (mountedRef.current && pickRequestRef.current === requestId) {
        setPicking(false);
      }
    }
  }

  const run = (
    initialEvent: ProgressEvent,
    startAction: (onProgress: (event: ProgressEvent) => void) => Promise<HostBootState>,
    done: string,
  ) => {
    setBusy(true);
    setMessage(null);
    setProgress(initialEvent);
    startAction((event) => {
      if (mountedRef.current) setProgress(event);
    })
      .then((state) => {
        if (!mountedRef.current) return;
        setMessage(`${done} (${state.phase})`);
        setBootPhrase("");
        setCleanupPhrase("");
        setRestartConfirmation("");
      })
      .catch((reason: unknown) => {
        if (!mountedRef.current) return;
        setMessage(String(reason));
        setBootPhrase("");
        setCleanupPhrase("");
      })
      .finally(() => {
        if (!mountedRef.current) return;
        status.refresh();
        plan.refresh();
        setProgress(null);
        setBusy(false);
      });
  };

  const sourceSettled = root === stagingRoot.trim() && (!localIso || activeDigest === sha256.trim());
  const data = sourceSettled ? plan.data : null;
  const planUpdating = !sourceSettled || plan.loading;
  const armable = data?.execution_enabled;
  const offlineResize = profile === WINDOWS_PROFILE && Boolean(data?.confirmation_phrase.startsWith("SHRINK "));
  const restart = offlineResize || restartNow;
  const expectedBootPhrase = data && data.confirmation_phrase + (restart ? " AND RESTART" : "");
  const restartPhrase = status.data?.phase === "armed" ? `RESTART INTO ${status.data.profile_id}` : null;

  const badge = pending
    ? {
        text: status.data?.phase === "failed" ? "Failed — cleanup needed" : "Transaction pending",
        tone: "high" as const,
      }
    : data && !status.loading && !status.error
      ? !data.execution_enabled
        ? { text: "Safe build (plan-only)", tone: "neutral" as const }
        : data.blockers.length === 0
          ? { text: "Ready", tone: "ready" as const }
          : { text: `${data.blockers.length} blocker(s)`, tone: "high" as const }
      : undefined;

  const defaultIsoCopy = custom || windows
    ? "Select an ISO from this PC"
    : imagePresent[profile]
      ? "Using the downloaded image"
      : "Default catalog image (download above first)";

  const recentEvents = status.data?.events ? status.data.events.slice(-6) : [];
  const activeProgress = busy
    ? progress
    : preparingRemotely
      ? {
          phase: "preparing",
          label: recentEvents[recentEvents.length - 1] ?? "Preparing installer in progress…",
          done: null,
          total: null,
          step: null,
          total_steps: null,
        }
      : null;

  return (
    <section>
      <SectionHead
        title="Boot Once Into an Installer"
        detail={
          message ??
          (data
            ? "Review the plan before preparing the installer."
            : plan.error
              ? "Could not build the boot plan."
              : "Checking boot readiness…")
        }
        loading={planUpdating || status.loading}
        risk={badge?.text}
        riskTone={badge?.tone}
      />

      {status.error ? (
        <p className="error-banner" role="alert">
          Transaction status error: {status.error}{" "}
          <button type="button" className="copy" disabled={!isLive()} onClick={status.refresh}>Retry</button>
        </p>
      ) : null}
      {plan.error ? (
        <p className="error-banner" role="alert">
          Plan error: {plan.error}{" "}
          <button type="button" className="copy" disabled={!isLive()} onClick={plan.refresh}>Retry</button>
        </p>
      ) : null}

      {activeProgress ? (
        <ProgressCard
          event={activeProgress}
          active
          countItems={activeProgress.phase === "cleanup"}
          caution={
            busy && activeProgress.phase !== "done"
              ? "Do not close the app or power off while boot or disk changes are running."
              : undefined
          }
        />
      ) : null}
      {(busy || preparingRemotely) && recentEvents.length > 0 ? (
        <details className="event-log" open>
          <summary>Live transaction events ({status.data?.events.length ?? 0})</summary>
          <ul>
            {recentEvents.map((entry, index) => (
              <li key={`${index}-${entry}`}>{entry}</li>
            ))}
          </ul>
        </details>
      ) : null}

      <ProfilePicker
        value={profile}
        disabled={picking || busy}
        onChange={(target) => {
          setProfile(target);
          setBootPhrase("");
          setMessage(null);
        }}
        extra={[CUSTOM_PROFILE]}
      />
      {!custom && !windows && (
        <ImagePanel
          key={profile}
          profile={profile}
          onChanged={plan.refresh}
          onStatusLoaded={handleImageLoaded}
        />
      )}
      <p className="action-row">
        <button type="button" className="copy" disabled={!isLive() || picking || busy} onClick={() => void pickIso(profile)}>
          {picking ? "Choosing…" : "Choose ISO…"}
        </button>
        <span>{iso || defaultIsoCopy}</span>
        {iso && (
          <button
            type="button"
            className="copy"
            disabled={picking || busy}
            onClick={() => {
              setIsoSelections((previous) => ({ ...previous, [profile]: { iso: "", sha256: "" } }));
              setBootPhrase("");
            }}
          >
            Clear selection
          </button>
        )}
      </p>
      {localIso && (
        <p className="field-row">
          <label>
            Expected SHA-256 from the vendor (recommended){" "}
            <input
              className="sha-input"
              size={48}
              value={sha256}
              disabled={busy}
              placeholder="64 hex digits"
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => {
                const value = event.target.value;
                setIsoSelections((previous) => ({
                  ...previous,
                  [profile]: { iso: previous[profile]?.iso ?? "", sha256: value },
                }));
                setBootPhrase("");
              }}
            />
          </label>
        </p>
      )}
      <details>
        <summary>
          Choose a staging volume manually{stagingRoot.trim() ? ` (override: ${stagingRoot.trim()})` : ""}
        </summary>
        <label className="field-row">
          Staging volume root{" "}
          <input
            value={stagingRoot}
            disabled={busy}
            placeholder="Automatic"
            onChange={(event) => {
              setStagingRoot(event.target.value);
              setBootPhrase("");
            }}
          />
        </label>
      </details>

      {status.data && (
        <div className="table-wrap">
          <table>
            <tbody>
              <Row name="Recorded transaction" value={status.data.plan_id} />
              <Row name="Phase" value={status.data.phase} />
              <Row name="Firmware entry" value={status.data.entry_id ?? "none"} />
            </tbody>
          </table>
        </div>
      )}

      {data && (
        <div className={planUpdating ? "is-refreshing" : undefined}>
          <div className="table-wrap">
            <table>
              <tbody>
                <Row name="Target" value={data.profile_name} />
                <Row name="ISO" value={data.iso_path || "none"} />
                <Row name="ISO identity" value={data.iso_verification.replaceAll("_", " ")} />
                <Row name="Staging volume" value={data.staging_volume_root || "unknown"} />
                <Row
                  name="RAM copy"
                  value={
                    data.target_kind === "windows_setup"
                      ? "n/a (Windows Setup)"
                      : data.ram_copy
                        ? data.recipe.family === "casper"
                          ? "yes (toram)"
                          : data.recipe.family === "nix_os"
                            ? "yes (copytoram)"
                            : "yes (rd.live.ram=1)"
                        : "no (keeps reading ISO from disk)"
                  }
                />
                <Row name="Real boot backend in this build" value={data.execution_enabled ? "yes" : "no (safe build)"} />
              </tbody>
            </table>
          </div>
          <ul className="steps">
            {data.blockers.map((item, index) => (
              <li key={`b-${index}-${item}`}><strong>blocker</strong><span>{item}</span></li>
            ))}
            {data.warnings.map((item, index) => (
              <li key={`w-${index}-${item}`}><strong>warning</strong><span>{item}</span></li>
            ))}
          </ul>
          <h3>Steps</h3>
          <ol>{data.steps.map((step, index) => <li key={`s-${index}-${step}`}>{step}</li>)}</ol>
          {armable && (
            <>
              <h3>Installer files</h3>
              <ul>
                {data.files.map((file) => (
                  <li key={`${file.location}:${file.relative_path}`}>[{file.location}] {file.relative_path}</li>
                ))}
              </ul>
              {data.grub_config && (
                <>
                  <h3>Generated GRUB configuration</h3>
                  <pre>{data.grub_config}</pre>
                </>
              )}
            </>
          )}
          <h3>If anything goes wrong</h3>
          <ul>{data.recovery.map((line, index) => <li key={`r-${index}-${line}`}>{line}</li>)}</ul>
          {!armable && <p className="muted">This target is plan-only.</p>}
        </div>
      )}

      {!pending && armable && data && data.blockers.length === 0 && (
        <p className="action-stack">
          <label>
            <input
              type="checkbox"
              checked={restart}
              disabled={busy || offlineResize}
              onChange={(event) => {
                setRestartNow(event.target.checked);
                setBootPhrase("");
              }}
            />{" "}
            Restart automatically after preparation
          </label>
          {restart && <strong>Save your work first. The computer will restart without another prompt.</strong>}
          {expectedBootPhrase && (
            <ConfirmationField
              expected={expectedBootPhrase}
              action="to confirm"
              value={bootPhrase}
              disabled={busy}
              onChange={setBootPhrase}
            />
          )}
        </p>
      )}

      {pending ? (
        <div className="pending-actions">
          {restartPhrase && (
            <>
              <h3>Next step: restart into the installer</h3>
              <p className="action-row">
                <ConfirmationField
                  expected={restartPhrase}
                  action="to restart the computer"
                  value={restartConfirmation}
                  disabled={busy}
                  onChange={setRestartConfirmation}
                />
                <button
                  type="button"
                  className="copy primary"
                  disabled={!isLive() || busy || status.loading || restartConfirmation !== restartPhrase}
                  onClick={() => {
                    setBusy(true);
                    setMessage("Verifying firmware selection and restarting…");
                    setProgress({
                      phase: "restarting",
                      label: "Verifying firmware selection and restarting…",
                      done: null,
                      total: null,
                      step: null,
                      total_steps: null,
                    });
                    bridge
                      .hostBootRestart(restartConfirmation)
                      .then(() => {
                        if (!mountedRef.current) return;
                        setRestartConfirmation("");
                        setMessage("Restart requested.");
                      })
                      .catch((reason: unknown) => {
                        if (mountedRef.current) setMessage(String(reason));
                      })
                      .finally(() => {
                        if (!mountedRef.current) return;
                        status.refresh();
                        setProgress(null);
                        setBusy(false);
                      });
                  }}
                >
                  Restart into installer
                </button>
              </p>
            </>
          )}
          <h3>{restartPhrase ? "Cancel or clean up after returning" : "Clean up pending transaction"}</h3>
          <p className="muted">
            {restartPhrase
              ? "Skip Clean up before restarting. Use it only to cancel this armed boot now, or after rebooting back into your original OS."
              : "Remove the recorded NoUSB boot entry and staged files."}
          </p>
          <p className="action-row">
            <ConfirmationField
              expected={CLEANUP_PHRASE}
              action="to confirm"
              value={cleanupPhrase}
              disabled={busy}
              onChange={setCleanupPhrase}
            />
            <button
              type="button"
              className="copy danger"
              disabled={!isLive() || busy || status.loading || cleanupPhrase !== CLEANUP_PHRASE}
              onClick={() =>
                run(
                  {
                    phase: "cleanup",
                    label: "Cleaning up boot files…",
                    done: null,
                    total: null,
                    step: 1,
                    total_steps: 4,
                  },
                  (onProgress) => bridge.hostBootCleanup(cleanupPhrase, onProgress),
                  "Cleanup finished",
                )
              }
            >
              Clean up
            </button>
          </p>
        </div>
      ) : armable && data ? (
        <button
          type="button"
          className="copy primary"
          disabled={
            !isLive() ||
            busy ||
            picking ||
            status.loading ||
            planUpdating ||
            !!status.error ||
            !data.execution_enabled ||
            data.blockers.length > 0 ||
            bootPhrase !== expectedBootPhrase
          }
          onClick={() =>
            run(
              {
                phase: "backing_up",
                label: windows
                  ? "Preparing Windows Setup media…"
                  : "Preparing and verifying the installer…",
                done: null,
                total: null,
                step: 1,
                total_steps: windows ? 8 : 9,
              },
              (onProgress) =>
                bridge.hostBootArm(
                  profile,
                  bootPhrase,
                  { ...source, stagingRoot: data.staging_volume_root },
                  onProgress,
                ),
              restart ? "Restart requested." : "Armed. Restart to boot the installer once.",
            )
          }
        >
          {restart ? "Prepare and restart" : "Arm one-shot boot"}
        </button>
      ) : null}
    </section>
  );
}

function Delivery() {
  const [profile, setProfile] = useState("ubuntu-24.04-server");
  const { data, error, loading } = useBridge<Record<string, unknown>>(
    () => bridge.delivery(profile),
    [profile],
  );
  return (
    <section>
      <SectionHead
        title="No-USB Delivery"
        detail="Feasibility for this host before planning or execution."
        loading={loading}
      />
      <ProfilePicker value={profile} onChange={setProfile} />
      {data ? (
        <pre className={loading ? "is-refreshing" : undefined}>{JSON.stringify(data, null, 2)}</pre>
      ) : (
        <div className="grid">
          <Panel title="Recommended design" text="Acquire the pinned official ISO, extract only declared Ubuntu boot assets, then copy live media to RAM after boot begins." />
          <Panel title="Firmware alternative" text="UEFI HTTP Boot avoids disk staging only when the firmware and preboot network device support it." />
          <Panel title="Bridge" text={error ?? "Loading delivery assessment…"} />
        </div>
      )}
    </section>
  );
}

function Evidence() {
  const { data, error, loading } = useBridge<VmEvidence[]>(bridge.vmEvidence);
  return (
    <section>
      <SectionHead
        title="Disposable VM Evidence"
        detail="Real QEMU runs, kept separate from host boot execution."
        loading={loading}
      />
      {loading && !data ? (
        <p className="loading-row"><Spinner label="Loading saved VM evidence…" /></p>
      ) : data && data.length > 0 ? (
        <div className="table-wrap">
          <table>
            <thead>
              <tr><th scope="col">Run</th><th scope="col">Key results</th></tr>
            </thead>
            <tbody>
              {data.map((item) => (
                <tr key={item.run}>
                  <td>{item.run}</td>
                  <td>{keyResults(item.report) || `${Object.keys(item.report).length} field(s) recorded`}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="grid">
          <Panel title="UEFI BootNext matrix" text="A disposable current OS arms BootNext with efibootmgr; the official installer chain runs exactly once and firmware falls back to the unchanged default after power loss at every step." />
          <Panel title="GRUB next_entry matrix" text="The same six-scenario power-loss matrix passes with grub-reboot semantics on the current OS's own GRUB." />
          <Panel title="Full installer in RAM" text="The pinned 3.2 GiB Server ISO continues from RAM after its EFI and HTTP sources are removed." />
          <Panel title="Bridge" text={error ?? "No saved VM evidence in this project yet."} />
        </div>
      )}
    </section>
  );
}

function Catalog() {
  const { data, error, loading } = useBridge<Profile[]>(bridge.catalog);
  const [signatures, setSignatures] = useState<
    Record<string, { state: "checking" | "ok" | "error"; text: string }>
  >({});

  const verify = (profile: string) => {
    setSignatures((current) => ({
      ...current,
      [profile]: { state: "checking", text: "Verifying signature…" },
    }));
    bridge
      .verifySignature(profile)
      .then((result: SignatureVerification) =>
        setSignatures((current) => ({
          ...current,
          [profile]: result.verified
            ? { state: "ok", text: `vendor-signed (${result.key_id})` }
            : { state: "error", text: "NOT verified" },
        })),
      )
      .catch((reason: unknown) =>
        setSignatures((current) => ({
          ...current,
          [profile]: { state: "error", text: String(reason) },
        })),
      );
  };

  return (
    <section>
      <SectionHead
        title="Installer Catalog"
        detail={error ?? "Versioned TOML profiles embedded in the workspace."}
        loading={loading}
      />
      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th scope="col">Profile</th>
              <th scope="col">Vendor</th>
              <th scope="col">Strategies</th>
              <th scope="col">Signature chain</th>
            </tr>
          </thead>
          <tbody>
            {(data ?? previewProfiles).map((profile) => {
              const entry = signatures[profile.id];
              return (
                <tr key={profile.id}>
                  <td>{profile.id}</td>
                  <td>{profile.vendor}</td>
                  <td>{profile.supported_staging_strategies.join(", ")}</td>
                  <td className="sig-cell">
                    {!profile.signing_key ? (
                      "no pinned vendor key (fails closed)"
                    ) : entry?.state === "checking" ? (
                      <Spinner label={entry.text} />
                    ) : (
                      <span className="sig-status">
                        {entry ? <span className={entry.state === "error" ? "error-text" : undefined}>{entry.text}</span> : null}
                        <button
                          type="button"
                          className="copy"
                          disabled={!isLive()}
                          onClick={() => verify(profile.id)}
                        >
                          {entry?.state === "error" ? "Retry" : entry?.state === "ok" ? "Re-verify" : "Verify"}
                        </button>
                      </span>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Planner() {
  const [profile, setProfile] = useState("ubuntu-24.04-desktop");
  const { data, error, loading } = useBridge<Record<string, unknown>>(
    () => bridge.planPreview("boot-once", profile),
    [profile],
  );
  const steps = (data?.steps as Array<{ id: string; title: string; risk: string }> | undefined) ?? [];
  const risk = data ? String(data.risk) : undefined;
  const riskTone =
    risk === "low" || risk === "medium" || risk === "high" || risk === "critical"
      ? risk
      : "neutral";
  return (
    <section>
      <SectionHead
        title="Plan Preview"
        detail={error ?? "Boot-once plan for this host; execution stays blocked."}
        loading={loading}
        risk={risk}
        riskTone={riskTone}
      />
      <ProfilePicker value={profile} onChange={setProfile} />
      {loading && steps.length === 0 ? (
        <p className="loading-row"><Spinner label="Building boot-once plan preview…" /></p>
      ) : (
        <ul className={`steps${loading ? " is-refreshing" : ""}`}>
          {steps.map((step) => (
            <li key={step.id}><strong>{step.risk}</strong><span>{step.title}</span></li>
          ))}
        </ul>
      )}
    </section>
  );
}

function Reports() {
  const { data, error, loading, refresh } = useBridge<SavedReport[]>(bridge.reports);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const act = (planId: string, action: "resume" | "rollback") => {
    setBusy(true);
    setMessage(`${action === "resume" ? "Resuming" : "Rolling back"} ${planId}…`);
    bridge
      .recover(planId, action)
      .then(() => {
        setMessage(`${action} completed for ${planId}`);
        refresh();
      })
      .catch((reason: unknown) => setMessage(String(reason)))
      .finally(() => setBusy(false));
  };

  const simulate = () => {
    setBusy(true);
    setMessage("Saving an interrupted boot-once simulation…");
    bridge
      .simulate("boot-once", "ubuntu-24.04-desktop", 2)
      .then(() => {
        setMessage("Saved an interrupted boot-once simulation.");
        refresh();
      })
      .catch((reason: unknown) => setMessage(String(reason)))
      .finally(() => setBusy(false));
  };

  const rows = data ?? [];
  return (
    <section>
      <SectionHead
        title="Execution Reports"
        detail={error ?? "Saved simulations with their recovery recommendation."}
        loading={loading || busy}
      />
      {message ? <p className="muted status-note" aria-live="polite">{message}</p> : null}
      <p className="action-row">
        <button type="button" className="copy primary" disabled={!isLive() || busy} onClick={simulate}>
          {busy ? "Working…" : "Simulate an interrupted boot-once"}
        </button>
      </p>
      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th scope="col">Plan</th>
              <th scope="col">Status</th>
              <th scope="col">Recommended</th>
              <th scope="col">Action</th>
            </tr>
          </thead>
          <tbody>
            {rows.length === 0 ? (
              <tr>
                <td colSpan={4} className="muted">
                  {loading ? "Loading saved reports…" : "No saved simulation reports yet."}
                </td>
              </tr>
            ) : (
              rows.map((report, index) => (
                <tr key={`${report.summary.plan_id}-${index}`}>
                  <td>{report.summary.plan_id}</td>
                  <td>{report.summary.status}</td>
                  <td>
                    <div>{report.recovery ? report.recovery.recommended.replaceAll("_", " ") : "unreadable"}</div>
                    {report.recovery && report.recovery.reasons.length > 0 ? (
                      <div className="muted small-note">{report.recovery.reasons.join("; ")}</div>
                    ) : null}
                  </td>
                  <td>
                    <span className="row-actions">
                      {report.recovery?.recommended === "resume" && (
                        <button
                          type="button"
                          className="copy"
                          disabled={!isLive() || busy}
                          onClick={() => act(report.summary.plan_id, "resume")}
                        >
                          Resume
                        </button>
                      )}
                      {(report.recovery?.recommended === "resume" ||
                        report.recovery?.recommended === "rollback") && (
                        <button
                          type="button"
                          className="copy"
                          disabled={!isLive() || busy}
                          onClick={() => act(report.summary.plan_id, "rollback")}
                        >
                          Roll back
                        </button>
                      )}
                    </span>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Diagnostics() {
  const [copied, setCopied] = useState<string | null>(null);
  const [copyError, setCopyError] = useState<string | null>(null);
  const timerRef = useRef<number | null>(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    };
  }, []);

  const copyCommand = async (command: string) => {
    setCopyError(null);
    if (!navigator.clipboard?.writeText) {
      setCopyError("Clipboard API is unavailable in this environment.");
      return;
    }
    try {
      await navigator.clipboard.writeText(command);
      if (!mountedRef.current) return;
      setCopied(command);
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => {
        if (mountedRef.current) setCopied(null);
      }, 1500);
    } catch (reason) {
      if (!mountedRef.current) return;
      setCopied(null);
      setCopyError(`Could not copy command: ${String(reason)}`);
    }
  };

  return (
    <section>
      <SectionHead
        title="Diagnostics"
        detail="Project-local bundle export with secret-like line redaction, and the CLI equivalents of every view."
      />
      <span className="sr-only" aria-live="polite">
        {copied ? "Command copied to clipboard." : ""}
      </span>
      {copyError ? <p className="error-banner" role="alert">{copyError}</p> : null}
      <div className="commands">
        {commands.map((command) => {
          const isCopied = copied === command;
          return (
            <div className="command-row" key={command}>
              <pre>{command}</pre>
              <button
                type="button"
                className={`copy${isCopied ? " copied" : ""}`}
                onClick={() => void copyCommand(command)}
              >
                {isCopied ? "Copied" : "Copy"}
              </button>
            </div>
          );
        })}
      </div>
    </section>
  );
}

const previewProfiles: Profile[] = [
  { id: "ubuntu-24.04-desktop", name: "Ubuntu Desktop", vendor: "Canonical", version: "24.04.4 LTS", supported_staging_strategies: ["iso_loopback", "kernel_initrd"], signing_key: "ubuntu-cdimage-2012" },
  { id: "ubuntu-24.04-server", name: "Ubuntu Server", vendor: "Canonical", version: "24.04.4 LTS", supported_staging_strategies: ["iso_loopback", "kernel_initrd"], signing_key: "ubuntu-cdimage-2012" },
  { id: "fedora-44-workstation", name: "Fedora Workstation", vendor: "Fedora Project", version: "44", supported_staging_strategies: ["iso_loopback"], signing_key: "fedora-44" },
  { id: "windows-11", name: "Windows 11", vendor: "Microsoft", version: "11", supported_staging_strategies: ["windows_mounted_iso_setup"], signing_key: null },
];

function ProfilePicker({
  value,
  onChange,
  extra = [],
  disabled = false,
}: {
  value: string;
  onChange: (value: string) => void;
  extra?: string[];
  disabled?: boolean;
}) {
  return (
    <p className="field-row">
      <label>
        Profile{" "}
        <select value={value} disabled={disabled} onChange={(event) => onChange(event.target.value)}>
          {previewProfiles.map((profile) => (
            <option key={profile.id} value={profile.id}>{profile.id}</option>
          ))}
          {extra.map((id) => (
            <option key={id} value={id}>{id === CUSTOM_PROFILE ? "custom (your own Linux live ISO)" : id}</option>
          ))}
        </select>
      </label>
    </p>
  );
}

function keyResults(report: Record<string, unknown>): string {
  const keys = [
    "backend",
    "one_shot_selection_proven",
    "power_loss_matrix_complete",
    "full_installer_payload_in_ram",
    "secure_boot_enabled",
    "signed_chain_accepted",
    "unsigned_loader_rejected",
    "host_boot_changes",
  ];
  return keys
    .filter((key) => key in report)
    .map((key) => `${key}=${String(report[key])}`)
    .join("  ");
}

function tri(value: boolean | null): string {
  return value === null ? "unknown" : value ? "yes" : "no";
}

function Row({ name, value }: { name: string; value: string }) {
  return (
    <tr>
      <th scope="row">{name}</th>
      <td>{value}</td>
    </tr>
  );
}

function SectionHead({
  title,
  detail,
  risk,
  riskTone = "neutral",
  loading = false,
}: {
  title: string;
  detail: string;
  risk?: string;
  riskTone?: "ready" | "low" | "medium" | "high" | "critical" | "neutral";
  loading?: boolean;
}) {
  return (
    <div className="section-head">
      <div>
        <h2>
          {title}
          {loading ? <span className="spinner heading-spinner" role="status" aria-label="Loading" /> : null}
        </h2>
        <p className="muted" aria-live="polite">{detail}</p>
      </div>
      {risk ? <span className={`risk ${riskTone}`}>{risk}</span> : null}
    </div>
  );
}

function Panel({ title, text }: { title: string; text: string }) {
  return (
    <div className="panel">
      <h3>{title}</h3>
      <p>{text}</p>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<App />);

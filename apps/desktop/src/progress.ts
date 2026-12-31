export interface IsoSelection {
  iso: string;
  sha256: string;
}

export interface SpeedSample {
  key: string;
  lastAt: number;
  lastDone: number;
  lastAdvanceAt: number;
  rate: number;
}

export interface SpeedInput {
  phase: string;
  step: number | null;
  done: number;
  total: number;
}

export const STALL_TIMEOUT_MS = 4000;

export const clampDone = (done: number, total: number): number =>
  total > 0 ? Math.min(Math.max(0, done), total) : Math.max(0, done);

export const formatBytes = (bytes: number): string => {
  if (bytes >= 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
  }
  return `${Math.round(bytes / (1024 * 1024))} MiB`;
};

export const formatDuration = (seconds: number): string => {
  const s = Math.max(0, Math.round(seconds));
  if (s >= 3600) {
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return `${h}h ${m}m`;
  }
  if (s >= 60) {
    const m = Math.floor(s / 60);
    const rem = s % 60;
    return `${m}m ${rem}s`;
  }
  return `${s}s`;
};

/** Updates a profile's selected ISO and atomically clears its SHA-256 when the path changes. */
export function pickIsoUpdate(
  previous: Record<string, IsoSelection>,
  profile: string,
  path: string,
): { next: Record<string, IsoSelection>; changed: boolean } {
  const current = previous[profile];
  const changed = current?.iso !== path;
  if (!changed) {
    return { next: previous, changed: false };
  }
  return {
    next: { ...previous, [profile]: { iso: path, sha256: "" } },
    changed: true,
  };
}

/** Prevents a debounced digest from one profile from leaking into another during transitions. */
export function resolveSettledDigest(
  settled: { profile: string; value: string },
  activeProfile: string,
  localIso: boolean,
): string {
  if (!localIso || settled.profile !== activeProfile) {
    return "";
  }
  return settled.value;
}

/** Only polls image_status while an external download is active and this view isn't streaming one. */
export const shouldPollImageStatus = (active: boolean, busy: boolean): boolean =>
  active && !busy;

/** Pure throughput/ETA update keeping rate stable across copying/verifying within the same step. */
export function updateSpeedSample(
  prev: SpeedSample | null,
  input: SpeedInput,
  now: number,
): { sample: SpeedSample; speedBps: number | null; etaSec: number | null } {
  const phaseGroup =
    input.phase === "copying" || input.phase === "verifying"
      ? `bytes:${input.step ?? ""}:${input.total}`
      : `${input.phase}:${input.step ?? ""}:${input.total}`;

  if (!prev || prev.key !== phaseGroup || input.done < prev.lastDone) {
    return {
      sample: {
        key: phaseGroup,
        lastAt: now,
        lastDone: input.done,
        lastAdvanceAt: now,
        rate: 0,
      },
      speedBps: null,
      etaSec: null,
    };
  }

  let sample = prev;
  if (input.done > prev.lastDone) {
    const dt = (now - prev.lastAt) / 1000;
    if (dt >= 0.4) {
      const instantRate = (input.done - prev.lastDone) / dt;
      const rate = prev.rate > 0 ? prev.rate * 0.65 + instantRate * 0.35 : instantRate;
      sample = {
        key: phaseGroup,
        lastAt: now,
        lastDone: input.done,
        lastAdvanceAt: now,
        rate,
      };
    }
  } else if (now - prev.lastAdvanceAt >= STALL_TIMEOUT_MS) {
    sample = { ...prev, rate: 0 };
  }

  if (sample.rate <= 0) {
    return { sample, speedBps: null, etaSec: null };
  }
  const remaining = Math.max(0, input.total - input.done);
  return {
    sample,
    speedBps: sample.rate,
    etaSec: remaining / sample.rate,
  };
}

export type IsoInfo = {
  path: string;
  name: string;
  size: number;
  validIso: boolean;
  hybridMbr: boolean;
  volumeId: string;
  kind: string;
  hasEfi: boolean;
  looksLikeWindows: boolean;
  looksLikeLinux: boolean;
  recommendedMode: string;
  notes: string[];
  maxFileSize: number;
  fileCount: number;
  needsNtfs: boolean;
};

export type HashResult = {
  sha256: string;
  md5: string;
  size: number;
};

export type Drive = {
  id: string;
  name: string;
  size: number;
  bus: string;
  removable: boolean;
  system: boolean;
  mounted: boolean;
};

export type WriteRequest = {
  isoPath: string;
  driveId: string;
  mode: string;
  partition: string;
  target: string;
  fileSystem: string;
  label: string;
  verify: boolean;
};

export type ProgressEvent = {
  phase: string;
  current: number;
  total: number;
  message: string;
};

export type LogEvent = {
  level: string;
  message: string;
};

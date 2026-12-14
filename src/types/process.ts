export interface Process {
  id: string;
  name: string;
  command: string;
  args: string[];
  status: "Running" | "Stopped" | "Crashed";
  pid?: number;
  autoRestart: boolean;
  autoStart: boolean;
  workingDir?: string;
  uptimeMs: number;
  // Frontend-only monotonic timestamp for local uptime interpolation.
  uptimeSampledAt?: number;
  crashCount: number;
}

export interface LogEntry {
  timestamp: string;
  level: "stdout" | "stderr";
  message: string;
}

export interface ProcessMetrics {
  cpuPercent: number;
  privateWorkingSetMb: number | null;
  workingSetMb: number | null;
  memoryPercent: number | null;
}

export const emptyProcessMetrics: Readonly<ProcessMetrics> = {
  cpuPercent: 0,
  privateWorkingSetMb: null,
  workingSetMb: null,
  memoryPercent: null,
};

export interface ProcessConfig {
  id: string;
  name: string;
  command: string;
  args: string[];
  autoRestart: boolean;
  autoStart: boolean;
  env?: Record<string, string>;
}

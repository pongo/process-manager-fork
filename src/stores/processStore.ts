import { defineStore } from "pinia";
import { reactive, ref } from "vue";
import { emptyProcessMetrics, type Process, type LogEntry, type ProcessMetrics } from "@/types/process";
import { invoke } from "@tauri-apps/api/core";

export const useProcessStore = defineStore("process", () => {
  const processes = ref<Process[]>([]);
  const selectedProcessId = ref<string | null>(null);
  const logs = reactive<Record<string, LogEntry[]>>({});
  const metrics = reactive<Record<string, ProcessMetrics>>({});
  const uptimeNow = ref(performance.now());

  const updateUptimeClock = () => {
    uptimeNow.value = performance.now();
  };

  const getUptime = (process: Process): number => {
    if (process.status !== "Running") return process.uptimeMs;
    const elapsed = Math.max(0, uptimeNow.value - (process.uptimeSampledAt ?? uptimeNow.value));
    return process.uptimeMs + elapsed;
  };

  const selectedProcess = () => {
    if (!selectedProcessId.value) return null;
    return processes.value.find((p) => p.id === selectedProcessId.value) || null;
  };

  const getProcessLogs = (id: string): LogEntry[] => {
    return logs[id] || [];
  };

  const getProcessMetrics = (id: string): ProcessMetrics => {
    return metrics[id] ?? { ...emptyProcessMetrics };
  };

  const addProcess = async (
    name: string,
    command: string,
    args: string[],
    workingDir?: string
  ) => {
    try {
      const id: string = await invoke("add_process", {
        name,
        command,
        args,
        workingDir: workingDir || null,
      });
      const newProcess: Process = {
        id,
        name,
        command,
        args,
        status: "Stopped",
        autoRestart: false,
        autoStart: false,
        workingDir: workingDir || undefined,
        uptimeMs: 0,
        crashCount: 0,
      };
      processes.value.push(newProcess);
      logs[id] = [];
      return id;
    } catch (error) {
      console.error("Failed to add process:", error);
      throw error;
    }
  };

  const removeProcess = async (id: string) => {
    try {
      await invoke("remove_process", { processId: id });
      processes.value = processes.value.filter((p) => p.id !== id);
      delete logs[id];
      delete metrics[id];
      if (selectedProcessId.value === id) {
        selectedProcessId.value = null;
      }
    } catch (error) {
      console.error("Failed to remove process:", error);
      throw error;
    }
  };

  const startProcess = async (id: string) => {
    try {
      const pid: number = await invoke("start_process", { processId: id });
      const process = processes.value.find((p) => p.id === id);
      if (process) {
        process.status = "Running";
        process.pid = pid;
        process.uptimeMs = 0;
        process.uptimeSampledAt = performance.now();
      }
    } catch (error) {
      console.error("Failed to start process:", error);
      throw error;
    }
  };

  const stopProcess = async (id: string) => {
    try {
      await invoke("stop_process", { processId: id });
      const process = processes.value.find((p) => p.id === id);
      if (process) {
        updateUptimeClock();
        process.uptimeMs = getUptime(process);
        process.status = "Stopped";
        process.pid = undefined;
        process.uptimeSampledAt = undefined;
      }
    } catch (error) {
      console.error("Failed to stop process:", error);
      throw error;
    }
  };

  const restartProcess = async (id: string) => {
    try {
      const pid: number = await invoke("restart_process", { processId: id });
      const process = processes.value.find((p) => p.id === id);
      if (process) {
        process.status = "Running";
        process.pid = pid;
        process.uptimeMs = 0;
        process.uptimeSampledAt = performance.now();
      }
    } catch (error) {
      console.error("Failed to restart process:", error);
      throw error;
    }
  };

  const updateProcess = async (
    id: string,
    autoRestart?: boolean,
    autoStart?: boolean,
    workingDir?: string,
    command?: { cmd: string; args: string[] }
  ) => {
    try {
      await invoke("update_process", {
        processId: id,
        autoRestart,
        autoStart,
        workingDir: workingDir !== undefined ? workingDir : null,
        command: command?.cmd,
        args: command?.args,
      });
      const process = processes.value.find((p) => p.id === id);
      if (process) {
        if (autoRestart !== undefined) process.autoRestart = autoRestart;
        if (autoStart !== undefined) process.autoStart = autoStart;
        if (workingDir !== undefined) process.workingDir = workingDir || undefined;
        if (command) {
          process.command = command.cmd;
          process.args = command.args;
        }
      }
    } catch (error) {
      console.error("Failed to update process:", error);
      throw error;
    }
  };

  const loadProcesses = async () => {
    try {
      const result: Process[] = await invoke("get_processes");
      updateUptimeClock();
      result.forEach((p) => { p.uptimeSampledAt = uptimeNow.value; });
      processes.value = result;
      result.forEach((p) => {
        if (!logs[p.id]) logs[p.id] = [];
        if (!metrics[p.id]) metrics[p.id] = { ...emptyProcessMetrics };
      });
    } catch (error) {
      console.error("Failed to load processes:", error);
      throw error;
    }
  };

  const loadLogs = async (id: string) => {
    try {
      const result: Array<{
        timestamp: string;
        level: string;
        message: string;
      }> = await invoke("get_logs", { processId: id });
      logs[id] = result.map((log) => ({
        timestamp: log.timestamp,
        level: (log.level === "stdout" ? "stdout" : "stderr") as
          | "stdout"
          | "stderr",
        message: log.message,
      }));
    } catch (error) {
      console.error("Failed to load logs:", error);
    }
  };

  const addLog = (id: string, log: LogEntry) => {
    if (!logs[id]) logs[id] = [];
    logs[id].push(log);
    // Keep only last 1000 logs
    if (logs[id].length > 1000) {
      logs[id] = logs[id].slice(-1000);
    }
  };

  const clearLogs = async (id: string) => {
    try {
      await invoke("clear_logs", { processId: id });
      logs[id] = [];
    } catch (error) {
      console.error("Failed to clear logs:", error);
      throw error;
    }
  };

  const updateMetrics = async (id: string, isCurrent: () => boolean = () => true) => {
    try {
      const result = await invoke<{
        cpu_percent: number;
        private_working_set_mb: number | null;
        working_set_mb: number | null;
        memory_percent: number | null;
      }>("get_metrics", { processId: id });
      if (!isCurrent()) return;
      metrics[id] = {
        cpuPercent: result.cpu_percent,
        privateWorkingSetMb: result.private_working_set_mb,
        workingSetMb: result.working_set_mb,
        memoryPercent: result.memory_percent,
      };
    } catch (error) {
      console.error("Failed to get metrics:", error);
    }
  };

  const saveConfig = async () => {
    try {
      await invoke("save_config");
    } catch (error) {
      console.error("Failed to save config:", error);
      throw error;
    }
  };

  const loadConfig = async () => {
    try {
      const result: Process[] = await invoke("load_config");
      processes.value = result;
      result.forEach((p) => {
        if (!logs[p.id]) logs[p.id] = [];
        if (!metrics[p.id]) metrics[p.id] = { ...emptyProcessMetrics };
      });
    } catch (error) {
      console.error("Failed to load config:", error);
      throw error;
    }
  };

  const startAll = async () => {
    try {
      await invoke("start_all");
    } catch (error) {
      console.error("Failed to start all:", error);
      throw error;
    }
  };

  const stopAll = async () => {
    try {
      await invoke("stop_all");
    } catch (error) {
      console.error("Failed to stop all:", error);
      throw error;
    }
  };

  return {
    processes,
    selectedProcessId,
    selectedProcess,
    addProcess,
    removeProcess,
    startProcess,
    stopProcess,
    restartProcess,
    updateProcess,
    loadProcesses,
    getUptime,
    updateUptimeClock,
    loadLogs,
    getProcessLogs,
    addLog,
    clearLogs,
    getProcessMetrics,
    updateMetrics,
    saveConfig,
    loadConfig,
    startAll,
    stopAll,
  };
});

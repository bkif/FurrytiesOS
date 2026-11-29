import type { HardwareMetrics, PerformanceProfile, ProcessEntry } from '../types/onyx';

const PROFILE_BASE: Record<
  PerformanceProfile,
  {
    governor: string;
    cpuBase: number;
    freqBase: number;
    gpuBase: number;
    gpuLimit: number;
    gpuTempBase: number;
  }
> = {
  gaming: {
    governor: 'performance',
    cpuBase: 36,
    freqBase: 4850,
    gpuBase: 64,
    gpuLimit: 320,
    gpuTempBase: 66,
  },
  'dev-ai': {
    governor: 'schedutil',
    cpuBase: 24,
    freqBase: 4120,
    gpuBase: 38,
    gpuLimit: 260,
    gpuTempBase: 54,
  },
  silent: {
    governor: 'powersave',
    cpuBase: 11,
    freqBase: 2450,
    gpuBase: 9,
    gpuLimit: 130,
    gpuTempBase: 41,
  },
};

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

export function createInitialMetrics(profile: PerformanceProfile): HardwareMetrics {
  const cfg = PROFILE_BASE[profile];
  const cores = Array.from({ length: 8 }, (_, i) => {
    const usage = clamp(cfg.cpuBase + ((i * 7) % 15) - 6, 3, 98);
    return {
      coreId: i,
      usagePercent: Number(usage.toFixed(1)),
      freqMhz: Math.round(cfg.freqBase + ((i % 3) - 1) * 140),
    };
  });

  const cpuTotal =
    cores.reduce((acc, c) => acc + c.usagePercent, 0) / cores.length;

  return {
    cpuTotalPercent: Number(cpuTotal.toFixed(1)),
    cpuAvgFreqMhz: cfg.freqBase,
    governor: cfg.governor,
    cores,
    loadAvg: [1.14, 0.92, 0.78],
    ramUsedGiB: 9.4,
    ramTotalGiB: 32.0,
    swapUsedGiB: 0.4,
    swapTotalGiB: 16.0,
    diskReadMiBs: 18.4,
    diskWriteMiBs: 6.2,
    gpuName: 'NVIDIA GeForce RTX 4080',
    gpuDriver: 'nvidia-open 570.124',
    gpuUtilPercent: cfg.gpuBase,
    vramUsedMiB: profile === 'dev-ai' ? 6840 : profile === 'gaming' ? 8120 : 1480,
    vramTotalMiB: 16384,
    gpuTempC: cfg.gpuTempBase,
    gpuPowerW: Math.round((cfg.gpuBase / 100) * cfg.gpuLimit * 0.85 + 24),
    gpuLimitW: cfg.gpuLimit,
    netRxMbps: 42.6,
    netTxMbps: 8.4,
    uptimeSecs: 14832,
  };
}

export function stepHardwareMetrics(
  prev: HardwareMetrics,
  profile: PerformanceProfile
): HardwareMetrics {
  const cfg = PROFILE_BASE[profile];
  const cores = prev.cores.map((c) => {
    const drift = (cfg.cpuBase - c.usagePercent) * 0.22;
    const jitter = (Math.random() - 0.48) * 9.5;
    const usage = clamp(c.usagePercent + drift + jitter, 2, 99);
    const freq = Math.round(
      clamp(
        cfg.freqBase + (usage - cfg.cpuBase) * 14 + (Math.random() - 0.5) * 120,
        1400,
        5400
      )
    );
    return {
      coreId: c.coreId,
      usagePercent: Number(usage.toFixed(1)),
      freqMhz: freq,
    };
  });

  const cpuTotal =
    cores.reduce((acc, c) => acc + c.usagePercent, 0) / cores.length;
  const avgFreq = Math.round(
    cores.reduce((acc, c) => acc + c.freqMhz, 0) / cores.length
  );

  const targetVram =
    profile === 'dev-ai' ? 6920 : profile === 'gaming' ? 8340 : 1480;
  const gpuUtil = clamp(
    prev.gpuUtilPercent + (cfg.gpuBase - prev.gpuUtilPercent) * 0.25 + (Math.random() - 0.5) * 6,
    2,
    99
  );
  const vram = Math.round(
    prev.vramUsedMiB + (targetVram - prev.vramUsedMiB) * 0.2 + (Math.random() - 0.5) * 45
  );
  const gpuTemp = clamp(
    prev.gpuTempC + (cfg.gpuTempBase - prev.gpuTempC) * 0.18 + (Math.random() - 0.5) * 1.4,
    34,
    84
  );
  const gpuPower = clamp(
    Math.round((gpuUtil / 100) * cfg.gpuLimit * 0.85 + 22 + (Math.random() - 0.5) * 8),
    18,
    cfg.gpuLimit
  );

  const ramUsed = clamp(
    prev.ramUsedGiB + (Math.random() - 0.5) * 0.14,
    6.2,
    26.5
  );

  return {
    ...prev,
    cpuTotalPercent: Number(cpuTotal.toFixed(1)),
    cpuAvgFreqMhz: avgFreq,
    governor: cfg.governor,
    cores,
    loadAvg: [
      Number(clamp(prev.loadAvg[0] + (Math.random() - 0.5) * 0.08, 0.2, 7.8).toFixed(2)),
      prev.loadAvg[1],
      prev.loadAvg[2],
    ],
    ramUsedGiB: Number(ramUsed.toFixed(2)),
    diskReadMiBs: Number(clamp(prev.diskReadMiBs + (Math.random() - 0.5) * 14, 0.4, 340).toFixed(1)),
    diskWriteMiBs: Number(clamp(prev.diskWriteMiBs + (Math.random() - 0.5) * 8, 0.2, 180).toFixed(1)),
    gpuUtilPercent: Number(gpuUtil.toFixed(1)),
    vramUsedMiB: clamp(vram, 512, prev.vramTotalMiB - 256),
    gpuTempC: Number(gpuTemp.toFixed(1)),
    gpuPowerW: gpuPower,
    gpuLimitW: cfg.gpuLimit,
    netRxMbps: Number(clamp(prev.netRxMbps + (Math.random() - 0.5) * 18, 0.5, 420).toFixed(1)),
    netTxMbps: Number(clamp(prev.netTxMbps + (Math.random() - 0.5) * 5, 0.2, 95).toFixed(1)),
    uptimeSecs: prev.uptimeSecs + 1,
  };
}

export const INITIAL_PROCESSES: ProcessEntry[] = [
  {
    pid: 412,
    ppid: 1,
    name: 'onyxd',
    user: 'root',
    state: 'Running',
    cpuPercent: 1.4,
    memMiB: 48,
    threads: 6,
    command: '/usr/bin/onyxd --socket /run/onyx/onyxd.sock',
  },
  {
    pid: 684,
    ppid: 412,
    name: 'onyx-compositor',
    user: 'onyx',
    state: 'Running',
    cpuPercent: 4.8,
    memMiB: 264,
    threads: 8,
    command: '/usr/bin/onyx-compositor --backend drm --glass kawase4',
  },
  {
    pid: 719,
    ppid: 684,
    name: 'onyx-shell',
    user: 'onyx',
    state: 'Running',
    cpuPercent: 2.6,
    memMiB: 186,
    threads: 5,
    command: '/usr/bin/onyx-shell --layer-shell',
  },
  {
    pid: 902,
    ppid: 1,
    name: 'pipewire',
    user: 'onyx',
    state: 'Sleeping',
    cpuPercent: 0.7,
    memMiB: 38,
    threads: 4,
    command: '/usr/bin/pipewire',
  },
  {
    pid: 1140,
    ppid: 1,
    name: 'ollama',
    user: 'onyx',
    state: 'Running',
    cpuPercent: 8.2,
    memMiB: 4210,
    threads: 16,
    command: '/usr/bin/ollama serve --model llama3.2:latest',
  },
  {
    pid: 1288,
    ppid: 684,
    name: 'onyx-code',
    user: 'onyx',
    state: 'Running',
    cpuPercent: 3.1,
    memMiB: 312,
    threads: 10,
    command: '/usr/bin/onyx-code /home/onyx/Projects/onyx-os',
  },
  {
    pid: 1310,
    ppid: 1288,
    name: 'rust-analyzer',
    user: 'onyx',
    state: 'Sleeping',
    cpuPercent: 2.9,
    memMiB: 1180,
    threads: 12,
    command: '/usr/bin/rust-analyzer --stdio',
  },
  {
    pid: 1495,
    ppid: 684,
    name: 'onyx-term',
    user: 'onyx',
    state: 'Sleeping',
    cpuPercent: 0.9,
    memMiB: 74,
    threads: 3,
    command: '/usr/bin/onyx-term --shell /bin/zsh',
  },
  {
    pid: 1520,
    ppid: 684,
    name: 'onyx-monitor',
    user: 'onyx',
    state: 'Running',
    cpuPercent: 1.8,
    memMiB: 96,
    threads: 4,
    command: '/usr/bin/onyx-monitor --ring-buffer 300',
  },
  {
    pid: 1642,
    ppid: 1,
    name: 'NetworkManager',
    user: 'root',
    state: 'Sleeping',
    cpuPercent: 0.2,
    memMiB: 28,
    threads: 3,
    command: '/usr/bin/NetworkManager --no-daemon',
  },
];

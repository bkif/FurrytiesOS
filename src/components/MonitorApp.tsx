import React, { useEffect, useState } from 'react';
import type { GraphicsBackendMode, MatugenPalette, PerformanceProfile } from '../types/os';

interface MonitorAppProps {
  palette: MatugenPalette;
  profile: PerformanceProfile;
  graphicsMode: GraphicsBackendMode;
}

function Sparkline({ data, color }: { data: number[]; color: string }) {
  const width = 220;
  const height = 44;
  const points = data
    .map((val, i) => {
      const x = (i / Math.max(data.length - 1, 1)) * width;
      const y = height - (Math.max(0, Math.min(100, val)) / 100) * (height - 6) - 3;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="w-full h-11 overflow-visible"
      aria-hidden="true"
    >
      <polyline
        fill="none"
        stroke={color}
        strokeWidth="1.75"
        strokeLinejoin="round"
        strokeLinecap="round"
        points={points}
      />
    </svg>
  );
}

const PROCESSES = [
  { pid: 412, name: 'furrytiesd', cpu: 0.4, mem: '14.2 MiB', state: 'Running' },
  { pid: 618, name: 'furryties-compositor', cpu: 2.8, mem: '62.5 MiB', state: 'Running' },
  { pid: 644, name: 'furryties-shell', cpu: 1.6, mem: '41.8 MiB', state: 'Running' },
  { pid: 702, name: 'pipewire', cpu: 0.3, mem: '11.4 MiB', state: 'Sleeping' },
  { pid: 819, name: 'furryties-settings', cpu: 0.9, mem: '29.1 MiB', state: 'Running' },
  { pid: 865, name: 'furryties-term', cpu: 0.5, mem: '22.6 MiB', state: 'Running' },
];

export const MonitorApp: React.FC<MonitorAppProps> = ({
  palette,
  profile,
  graphicsMode,
}) => {
  const [cpuSeries, setCpuSeries] = useState<number[]>(() =>
    Array.from({ length: 24 }, (_, i) => 16 + Math.sin(i * 0.5) * 6)
  );
  const [ramSeries, setRamSeries] = useState<number[]>(() =>
    Array.from({ length: 24 }, (_, i) => 31 + Math.cos(i * 0.3) * 2.5)
  );
  const [gpuSeries, setGpuSeries] = useState<number[]>(() =>
    Array.from({ length: 24 }, (_, i) => 22 + Math.sin(i * 0.4) * 5)
  );

  useEffect(() => {
    const baseCpu = profile === 'gaming' ? 34 : profile === 'dev-ai' ? 28 : 14;
    const baseGpu = graphicsMode === 'vm-llvmpipe' ? 0 : profile === 'gaming' ? 48 : 19;

    const timer = window.setInterval(() => {
      setCpuSeries((prev) => [
        ...prev.slice(1),
        Math.max(4, Math.min(95, baseCpu + (Math.random() - 0.45) * 14)),
      ]);
      setRamSeries((prev) => [
        ...prev.slice(1),
        Math.max(18, Math.min(88, prev[prev.length - 1] + (Math.random() - 0.5) * 1.4)),
      ]);
      setGpuSeries((prev) => [
        ...prev.slice(1),
        graphicsMode === 'vm-llvmpipe'
          ? 0
          : Math.max(2, Math.min(96, baseGpu + (Math.random() - 0.45) * 12)),
      ]);
    }, 1000);

    return () => window.clearInterval(timer);
  }, [profile, graphicsMode]);

  const cpuNow = cpuSeries[cpuSeries.length - 1];
  const ramNow = ramSeries[ramSeries.length - 1];
  const gpuNow = gpuSeries[gpuSeries.length - 1];
  const isVmFallback = graphicsMode === 'vm-llvmpipe';

  return (
    <div className="p-6 space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-white/10 pb-4">
        <div>
          <h2 className="text-lg font-semibold text-white">System Telemetry</h2>
          <p className="text-xs text-slate-400 mt-1">
            Live ring-buffer metrics streamed over /run/furrytiesd.sock
          </p>
        </div>
        <div className="text-xs text-slate-300 flex items-center gap-2">
          <span>Backend: {isVmFallback ? 'VM Software Fallback (llvmpipe)' : 'Hardware DRM/KMS'}</span>
          <span className="text-slate-500">·</span>
          <span className="capitalize">Profile: {profile}</span>
        </div>
      </div>

      {/* 3 Metric Strips */}
      <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
        <div className="rounded-xl border border-white/10 bg-white/[0.03] p-4 space-y-3">
          <div className="flex items-baseline justify-between">
            <span className="text-xs font-medium text-slate-300">CPU Utilization</span>
            <span className="font-mono text-xl font-semibold text-white tabular-nums">
              {cpuNow.toFixed(1)}%
            </span>
          </div>
          <Sparkline data={cpuSeries} color={palette.primary} />
          <div className="text-[11px] text-slate-400 font-mono tabular-nums">
            4 vCPU · Thermal: {isVmFallback ? 'N/A (VM fallback)' : '48.2 °C'}
          </div>
        </div>

        <div className="rounded-xl border border-white/10 bg-white/[0.03] p-4 space-y-3">
          <div className="flex items-baseline justify-between">
            <span className="text-xs font-medium text-slate-300">Memory (RAM)</span>
            <span className="font-mono text-xl font-semibold text-white tabular-nums">
              {ramNow.toFixed(1)}%
            </span>
          </div>
          <Sparkline data={ramSeries} color={palette.secondary} />
          <div className="text-[11px] text-slate-400 font-mono tabular-nums">
            {(ramNow * 0.08192).toFixed(2)} GiB / 8.00 GiB
          </div>
        </div>

        <div className="rounded-xl border border-white/10 bg-white/[0.03] p-4 space-y-3">
          <div className="flex items-baseline justify-between">
            <span className="text-xs font-medium text-slate-300">GPU & Display</span>
            <span className="font-mono text-xl font-semibold text-white tabular-nums">
              {isVmFallback ? '0.0%' : `${gpuNow.toFixed(1)}%`}
            </span>
          </div>
          <Sparkline data={gpuSeries} color={isVmFallback ? '#64748b' : palette.primary} />
          <div className="text-[11px] text-slate-400 font-mono truncate">
            {isVmFallback
              ? 'Safe fallback · NVML absent (0% / N/A)'
              : 'DRM/KMS Atomic · 60 Hz · GLES3'}
          </div>
        </div>
      </div>

      {/* Process Table */}
      <div className="space-y-2.5">
        <div className="text-xs font-medium text-slate-300">Active FurrytiesOS Processes</div>
        <div className="border border-white/10 rounded-xl overflow-hidden">
          <table className="w-full text-left text-xs">
            <thead className="bg-white/[0.04] text-slate-400 border-b border-white/10">
              <tr>
                <th className="py-2.5 px-4 font-medium">PID</th>
                <th className="py-2.5 px-4 font-medium">Process</th>
                <th className="py-2.5 px-4 font-medium text-right">CPU</th>
                <th className="py-2.5 px-4 font-medium text-right">RSS</th>
                <th className="py-2.5 px-4 font-medium text-right">State</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-white/8">
              {PROCESSES.map((proc) => (
                <tr key={proc.pid} className="hover:bg-white/[0.04] transition-colors">
                  <td className="py-2.5 px-4 font-mono tabular-nums text-slate-400">{proc.pid}</td>
                  <td className="py-2.5 px-4 font-mono text-white">{proc.name}</td>
                  <td className="py-2.5 px-4 font-mono tabular-nums text-right text-slate-200">
                    {proc.cpu.toFixed(1)}%
                  </td>
                  <td className="py-2.5 px-4 font-mono tabular-nums text-right text-slate-300">
                    {proc.mem}
                  </td>
                  <td className="py-2.5 px-4 text-right text-slate-300">{proc.state}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};

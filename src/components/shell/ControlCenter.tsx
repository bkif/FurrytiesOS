import React from 'react';
import {
  BellOff,
  Bluetooth,
  Lock,
  Moon,
  Sun,
  Volume2,
  VolumeX,
  Wifi,
  SunMedium,
} from 'lucide-react';
import { useOnyx } from '../../context/OnyxContext';
import { GLASS_PRESETS } from '../../engine/themeEngine';
import type { PerformanceProfile } from '../../types/onyx';

export const ControlCenter: React.FC = () => {
  const {
    controlCenterOpen,
    theme,
    setDarkMode,
    setGlassPreset,
    profile,
    setProfile,
    volume,
    muted,
    setVolume,
    toggleMute,
    brightness,
    setBrightness,
    wifiEnabled,
    setWifiEnabled,
    wifiSsid,
    bluetoothEnabled,
    setBluetoothEnabled,
    dndEnabled,
    setDndEnabled,
    lockSession,
  } = useOnyx();

  if (!controlCenterOpen) return null;

  const profiles: { id: PerformanceProfile; label: string }[] = [
    { id: 'silent', label: 'Silent' },
    { id: 'dev-ai', label: 'Dev / AI' },
    { id: 'gaming', label: 'Gaming' },
  ];

  return (
    <aside
      aria-label="Control Center"
      className="fixed top-15 right-3 z-50 w-80 p-4 onyx-glass-elevated flex flex-col gap-4"
      style={{ color: theme.onSurface }}
    >
      <div className="flex items-center justify-between">
        <span className="text-sm font-semibold">Control Center</span>
        <button
          onClick={lockSession}
          className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-xs font-medium hover:bg-white/10 transition-colors cursor-pointer whitespace-nowrap"
          style={{ color: theme.onSurfaceVariant }}
        >
          <Lock className="w-3.5 h-3.5" />
          Lock
        </button>
      </div>

      {/* Quick toggles */}
      <div className="grid grid-cols-2 gap-2">
        <button
          onClick={() => setWifiEnabled(!wifiEnabled)}
          className="flex items-center gap-2.5 p-2.5 rounded-xl text-left transition-colors cursor-pointer border"
          style={{
            backgroundColor: wifiEnabled ? theme.primaryContainer : 'transparent',
            color: wifiEnabled ? theme.onPrimaryContainer : theme.onSurface,
            borderColor: theme.outline,
          }}
        >
          <Wifi className="w-4 h-4 shrink-0" />
          <div className="min-w-0">
            <div className="text-xs font-semibold">Wi-Fi</div>
            <div className="text-[11px] opacity-75 truncate">
              {wifiEnabled ? wifiSsid : 'Off'}
            </div>
          </div>
        </button>

        <button
          onClick={() => setBluetoothEnabled(!bluetoothEnabled)}
          className="flex items-center gap-2.5 p-2.5 rounded-xl text-left transition-colors cursor-pointer border"
          style={{
            backgroundColor: bluetoothEnabled ? theme.primaryContainer : 'transparent',
            color: bluetoothEnabled ? theme.onPrimaryContainer : theme.onSurface,
            borderColor: theme.outline,
          }}
        >
          <Bluetooth className="w-4 h-4 shrink-0" />
          <div className="min-w-0">
            <div className="text-xs font-semibold">Bluetooth</div>
            <div className="text-[11px] opacity-75 truncate">
              {bluetoothEnabled ? 'Ready' : 'Off'}
            </div>
          </div>
        </button>

        <button
          onClick={() => setDarkMode(!theme.darkMode)}
          className="flex items-center gap-2.5 p-2.5 rounded-xl text-left transition-colors cursor-pointer border"
          style={{
            backgroundColor: theme.darkMode ? theme.primaryContainer : 'transparent',
            color: theme.darkMode ? theme.onPrimaryContainer : theme.onSurface,
            borderColor: theme.outline,
          }}
        >
          {theme.darkMode ? (
            <Moon className="w-4 h-4 shrink-0" />
          ) : (
            <Sun className="w-4 h-4 shrink-0" />
          )}
          <div className="min-w-0">
            <div className="text-xs font-semibold">Polarity</div>
            <div className="text-[11px] opacity-75">
              {theme.darkMode ? 'Dark Obsidian' : 'Light Crystal'}
            </div>
          </div>
        </button>

        <button
          onClick={() => setDndEnabled(!dndEnabled)}
          className="flex items-center gap-2.5 p-2.5 rounded-xl text-left transition-colors cursor-pointer border"
          style={{
            backgroundColor: dndEnabled ? theme.primaryContainer : 'transparent',
            color: dndEnabled ? theme.onPrimaryContainer : theme.onSurface,
            borderColor: theme.outline,
          }}
        >
          <BellOff className="w-4 h-4 shrink-0" />
          <div className="min-w-0">
            <div className="text-xs font-semibold">Do Not Disturb</div>
            <div className="text-[11px] opacity-75">
              {dndEnabled ? 'Silenced' : 'Normal'}
            </div>
          </div>
        </button>
      </div>

      {/* Performance Profile */}
      <div className="flex flex-col gap-1.5">
        <span className="text-xs font-medium" style={{ color: theme.onSurfaceVariant }}>
          Performance Profile
        </span>
        <div
          className="grid grid-cols-3 gap-1 p-1 rounded-xl border"
          style={{ borderColor: theme.outline }}
        >
          {profiles.map((p) => {
            const active = profile === p.id;
            return (
              <button
                key={p.id}
                onClick={() => setProfile(p.id)}
                className="py-1.5 px-2 rounded-lg text-xs font-medium transition-colors cursor-pointer whitespace-nowrap"
                style={{
                  backgroundColor: active ? theme.primary : 'transparent',
                  color: active ? theme.onPrimary : theme.onSurfaceVariant,
                }}
              >
                {p.label}
              </button>
            );
          })}
        </div>
      </div>

      {/* Audio & Brightness Sliders */}
      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-2.5">
          <button
            onClick={toggleMute}
            aria-label="Toggle mute"
            className="p-1.5 rounded-lg hover:bg-white/10 cursor-pointer"
          >
            {muted ? <VolumeX className="w-4 h-4" /> : <Volume2 className="w-4 h-4" />}
          </button>
          <input
            type="range"
            min={0}
            max={100}
            value={muted ? 0 : Math.round(volume * 100)}
            onChange={(e) => setVolume(Number(e.target.value) / 100)}
            className="flex-1 accent-current cursor-pointer"
            style={{ color: theme.primary }}
            aria-label="Volume"
          />
          <span className="w-9 text-right text-xs font-mono tabular-nums opacity-80">
            {muted ? '0%' : `${Math.round(volume * 100)}%`}
          </span>
        </div>

        <div className="flex items-center gap-2.5">
          <span className="p-1.5">
            <SunMedium className="w-4 h-4" />
          </span>
          <input
            type="range"
            min={25}
            max={100}
            value={Math.round(brightness * 100)}
            onChange={(e) => setBrightness(Number(e.target.value) / 100)}
            className="flex-1 accent-current cursor-pointer"
            style={{ color: theme.primary }}
            aria-label="Brightness"
          />
          <span className="w-9 text-right text-xs font-mono tabular-nums opacity-80">
            {Math.round(brightness * 100)}%
          </span>
        </div>
      </div>

      {/* Liquid Glass Preset Quick Picker */}
      <div className="flex flex-col gap-1.5">
        <span className="text-xs font-medium" style={{ color: theme.onSurfaceVariant }}>
          Liquid Glass Material
        </span>
        <div className="grid grid-cols-2 gap-1.5">
          {GLASS_PRESETS.map((gp) => {
            const active = theme.preset === gp.id;
            return (
              <button
                key={gp.id}
                onClick={() => setGlassPreset(gp.id)}
                className="px-2.5 py-1.5 rounded-lg text-xs font-medium text-left truncate border transition-colors cursor-pointer"
                style={{
                  backgroundColor: active ? theme.primaryContainer : 'transparent',
                  color: active ? theme.onPrimaryContainer : theme.onSurface,
                  borderColor: active ? theme.primary : theme.outline,
                }}
              >
                {gp.label}
              </button>
            );
          })}
        </div>
      </div>
    </aside>
  );
};

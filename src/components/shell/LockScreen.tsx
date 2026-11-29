import React, { useEffect, useState } from 'react';
import { LockOpen } from 'lucide-react';
import { useOnyx } from '../../context/OnyxContext';

export const LockScreen: React.FC = () => {
  const { locked, unlockSession, theme, profile, keymap } = useOnyx();
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    if (!locked) return;
    const id = window.setInterval(() => setNow(new Date()), 1000);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        unlockSession();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.clearInterval(id);
      window.removeEventListener('keydown', onKey);
    };
  }, [locked, unlockSession]);

  if (!locked) return null;

  return (
    <div className="fixed inset-0 z-60 flex flex-col items-center justify-center bg-black/55 backdrop-blur-2xl text-white">
      <div className="flex flex-col items-center text-center gap-3 px-8 py-10 onyx-glass-elevated max-w-md w-full mx-4">
        <div className="text-6xl font-mono font-semibold tracking-tight tabular-nums">
          {now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
        </div>
        <div className="text-sm opacity-75">
          {now.toLocaleDateString([], {
            weekday: 'long',
            month: 'long',
            day: 'numeric',
          })}
        </div>

        <div className="mt-4 text-xs font-mono opacity-65">
          onyx@arch-onyx · {profile} · {keymap}
        </div>

        <button
          onClick={unlockSession}
          className="mt-6 flex items-center gap-2 px-5 py-2.5 rounded-xl text-sm font-semibold transition-transform active:scale-95 cursor-pointer"
          style={{
            backgroundColor: theme.primary,
            color: theme.onPrimary,
          }}
        >
          <LockOpen className="w-4 h-4" />
          Unlock Session
        </button>
      </div>
    </div>
  );
};

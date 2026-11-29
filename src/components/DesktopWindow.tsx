import React, { useRef } from 'react';
import { Maximize2, Minimize2, Minus, X } from 'lucide-react';
import type { MatugenPalette, WindowState } from '../types/os';

interface DesktopWindowProps {
  win: WindowState;
  isFocused: boolean;
  palette: MatugenPalette;
  cornerRadiusPx: number;
  onFocus: () => void;
  onClose: () => void;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onMove: (x: number, y: number) => void;
  children: React.ReactNode;
}

export const DesktopWindow: React.FC<DesktopWindowProps> = ({
  win,
  isFocused,
  palette,
  cornerRadiusPx,
  onFocus,
  onClose,
  onMinimize,
  onToggleMaximize,
  onMove,
  children,
}) => {
  const dragOrigin = useRef<{ startX: number; startY: number; winX: number; winY: number } | null>(
    null
  );

  if (!win.isOpen || win.isMinimized) return null;

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (win.isMaximized) return;
    if ((e.target as HTMLElement).closest('button')) return;
    onFocus();
    dragOrigin.current = {
      startX: e.clientX,
      startY: e.clientY,
      winX: win.x,
      winY: win.y,
    };
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragOrigin.current) return;
    const dx = e.clientX - dragOrigin.current.startX;
    const dy = e.clientY - dragOrigin.current.startY;
    const nextX = Math.max(12, Math.min(window.innerWidth - 260, dragOrigin.current.winX + dx));
    const nextY = Math.max(56, Math.min(window.innerHeight - 140, dragOrigin.current.winY + dy));
    onMove(nextX, nextY);
  };

  const handlePointerUp = () => {
    dragOrigin.current = null;
  };

  const style: React.CSSProperties = win.isMaximized
    ? {
        top: 60,
        left: 16,
        right: 16,
        bottom: 84,
        zIndex: win.zIndex,
        borderRadius: `${cornerRadiusPx}px`,
        borderColor: isFocused ? palette.rimRgba : 'rgba(255,255,255,0.12)',
      }
    : {
        top: win.y,
        left: win.x,
        width: `min(${win.width}px, calc(100vw - 32px))`,
        height: `min(${win.height}px, calc(100vh - 150px))`,
        zIndex: win.zIndex,
        borderRadius: `${cornerRadiusPx}px`,
        borderColor: isFocused ? palette.rimRgba : 'rgba(255,255,255,0.12)',
      };

  return (
    <section
      aria-label={win.title}
      onMouseDown={onFocus}
      className="fixed liquid-glass-strong flex flex-col overflow-hidden transition-shadow duration-150"
      style={style}
    >
      {/* Window Titlebar */}
      <div
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onDoubleClick={onToggleMaximize}
        className="h-11 px-4 border-b border-white/10 flex items-center justify-between gap-4 select-none cursor-grab active:cursor-grabbing shrink-0"
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <span className="text-sm font-semibold text-white truncate">{win.title}</span>
          <span className="text-slate-500 text-xs" aria-hidden="true">·</span>
          <span className="font-mono text-xs text-slate-400 truncate">{win.binary}</span>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={onMinimize}
            aria-label={`Minimize ${win.title}`}
            className="h-7 w-7 rounded-md flex items-center justify-center text-slate-400 hover:text-white hover:bg-white/10 transition-colors"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={onToggleMaximize}
            aria-label={win.isMaximized ? `Restore ${win.title}` : `Maximize ${win.title}`}
            className="h-7 w-7 rounded-md flex items-center justify-center text-slate-400 hover:text-white hover:bg-white/10 transition-colors"
          >
            {win.isMaximized ? (
              <Minimize2 className="w-3.5 h-3.5" />
            ) : (
              <Maximize2 className="w-3.5 h-3.5" />
            )}
          </button>
          <button
            type="button"
            onClick={onClose}
            aria-label={`Close ${win.title}`}
            className="h-7 w-7 rounded-md flex items-center justify-center text-slate-400 hover:text-rose-300 hover:bg-rose-500/15 transition-colors"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Window Content */}
      <div className="flex-1 min-h-0 overflow-auto">{children}</div>
    </section>
  );
};

import React, { useRef } from 'react';
import {
  Maximize2,
  Minimize2,
  Minus,
  Move,
  PanelTop,
  X,
} from 'lucide-react';
import { useOnyx } from '../../context/OnyxContext';
import type { DesktopWindow } from '../../types/onyx';

interface WindowFrameProps {
  win: DesktopWindow;
  tiledStyle?: React.CSSProperties;
  children: React.ReactNode;
}

export const WindowFrame: React.FC<WindowFrameProps> = ({
  win,
  tiledStyle,
  children,
}) => {
  const {
    focusWindow,
    closeWindow,
    minimizeWindow,
    toggleFullscreenWindow,
    toggleFloatWindow,
    moveWindow,
    resizeWindow,
    theme,
  } = useOnyx();

  const dragOrigin = useRef<{ mx: number; my: number; wx: number; wy: number } | null>(
    null
  );
  const resizeOrigin = useRef<{
    mx: number;
    my: number;
    ww: number;
    wh: number;
  } | null>(null);

  const startDrag = (e: React.PointerEvent) => {
    if (!win.floating || win.fullscreen) return;
    if ((e.target as HTMLElement).closest('button')) return;
    e.preventDefault();
    focusWindow(win.id);
    dragOrigin.current = {
      mx: e.clientX,
      my: e.clientY,
      wx: win.x,
      wy: win.y,
    };

    const onMove = (ev: PointerEvent) => {
      if (!dragOrigin.current) return;
      const dx = ev.clientX - dragOrigin.current.mx;
      const dy = ev.clientY - dragOrigin.current.my;
      moveWindow(
        win.id,
        Math.max(12, Math.min(window.innerWidth - 200, dragOrigin.current.wx + dx)),
        Math.max(52, Math.min(window.innerHeight - 140, dragOrigin.current.wy + dy))
      );
    };

    const onUp = () => {
      dragOrigin.current = null;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  };

  const startResize = (e: React.PointerEvent) => {
    if (!win.floating || win.fullscreen) return;
    e.preventDefault();
    e.stopPropagation();
    focusWindow(win.id);
    resizeOrigin.current = {
      mx: e.clientX,
      my: e.clientY,
      ww: win.width,
      wh: win.height,
    };

    const onMove = (ev: PointerEvent) => {
      if (!resizeOrigin.current) return;
      const dx = ev.clientX - resizeOrigin.current.mx;
      const dy = ev.clientY - resizeOrigin.current.my;
      resizeWindow(
        win.id,
        resizeOrigin.current.ww + dx,
        resizeOrigin.current.wh + dy
      );
    };

    const onUp = () => {
      resizeOrigin.current = null;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  };

  const frameStyle: React.CSSProperties = win.fullscreen
    ? {
        position: 'fixed',
        top: 54,
        left: 12,
        right: 12,
        bottom: 76,
        zIndex: 35,
      }
    : win.floating
    ? {
        position: 'fixed',
        left: win.x,
        top: win.y,
        width: win.width,
        height: win.height,
        zIndex: win.zIndex,
      }
    : {
        ...tiledStyle,
        zIndex: win.focused ? 20 : 15,
      };

  return (
    <section
      onPointerDown={() => focusWindow(win.id)}
      style={{
        ...frameStyle,
        borderColor: win.focused ? theme.primary : undefined,
      }}
      className="onyx-glass flex flex-col overflow-hidden transition-shadow duration-150"
    >
      {/* Window Titlebar */}
      <div
        onPointerDown={startDrag}
        className={`h-9 px-3 flex items-center justify-between gap-3 border-b shrink-0 ${
          win.floating && !win.fullscreen ? 'cursor-grab active:cursor-grabbing' : ''
        }`}
        style={{
          borderColor: theme.outline,
          backgroundColor: theme.darkMode
            ? 'rgba(255,255,255,0.03)'
            : 'rgba(15,23,42,0.03)',
        }}
      >
        <div className="flex items-center gap-2 min-w-0">
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{
              backgroundColor: win.focused ? theme.primary : theme.onSurfaceVariant,
              opacity: win.focused ? 1 : 0.4,
            }}
          />
          <span
            className="text-xs font-medium truncate"
            style={{ color: theme.onSurface }}
          >
            {win.title}
          </span>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <button
            onClick={() => toggleFloatWindow(win.id)}
            title={win.floating ? 'Snap to Tiling Layout' : 'Float Window'}
            className="p-1.5 rounded-md hover:bg-white/10 transition-colors cursor-pointer"
            style={{ color: theme.onSurfaceVariant }}
          >
            {win.floating ? (
              <PanelTop className="w-3.5 h-3.5" />
            ) : (
              <Move className="w-3.5 h-3.5" />
            )}
          </button>
          <button
            onClick={() => minimizeWindow(win.id)}
            title="Minimize"
            className="p-1.5 rounded-md hover:bg-white/10 transition-colors cursor-pointer"
            style={{ color: theme.onSurfaceVariant }}
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => toggleFullscreenWindow(win.id)}
            title={win.fullscreen ? 'Restore' : 'Fullscreen'}
            className="p-1.5 rounded-md hover:bg-white/10 transition-colors cursor-pointer"
            style={{ color: theme.onSurfaceVariant }}
          >
            {win.fullscreen ? (
              <Minimize2 className="w-3.5 h-3.5" />
            ) : (
              <Maximize2 className="w-3.5 h-3.5" />
            )}
          </button>
          <button
            onClick={() => closeWindow(win.id)}
            title="Close Window"
            className="p-1.5 rounded-md hover:bg-red-500/20 hover:text-red-400 transition-colors cursor-pointer"
            style={{ color: theme.onSurfaceVariant }}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* App Content */}
      <div className="flex-1 min-h-0 overflow-hidden relative">{children}</div>

      {/* Floating Resize Handle */}
      {win.floating && !win.fullscreen && (
        <div
          onPointerDown={startResize}
          title="Resize window"
          className="absolute right-0 bottom-0 w-4 h-4 cursor-nwse-resize"
        />
      )}
    </section>
  );
};

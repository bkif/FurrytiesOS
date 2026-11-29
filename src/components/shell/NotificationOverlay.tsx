import React from 'react';
import { Bell, Cpu, Keyboard, LayoutGrid, SunMedium, Trash2, Volume2, X } from 'lucide-react';
import { useOnyx } from '../../context/OnyxContext';

export const NotificationOverlay: React.FC = () => {
  const {
    toasts,
    dismissToast,
    notifications,
    notificationsOpen,
    clearNotifications,
    osd,
    theme,
  } = useOnyx();

  return (
    <>
      {/* Live Toast Stack */}
      {toasts.length > 0 && (
        <div className="fixed top-15 right-3 z-45 w-80 flex flex-col gap-2 pointer-events-none">
          {toasts.map((toast) => (
            <div
              key={toast.id}
              className="pointer-events-auto p-3.5 onyx-glass-elevated flex items-start justify-between gap-3"
              style={{ color: theme.onSurface }}
            >
              <div className="min-w-0">
                <div className="text-[11px] font-mono opacity-65 mb-0.5">
                  {toast.appName}
                </div>
                <div className="text-xs font-semibold">{toast.title}</div>
                <div className="text-xs opacity-80 mt-0.5 leading-relaxed">
                  {toast.body}
                </div>
              </div>
              <button
                onClick={() => dismissToast(toast.id)}
                className="p-1 rounded-md hover:bg-white/10 cursor-pointer shrink-0"
                aria-label="Dismiss notification"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Notification History Drawer */}
      {notificationsOpen && (
        <aside
          aria-label="Notifications"
          className="fixed top-15 right-3 z-50 w-84 max-h-[70vh] p-4 onyx-glass-elevated flex flex-col gap-3"
          style={{ color: theme.onSurface }}
        >
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Bell className="w-4 h-4" />
              <span className="text-sm font-semibold">Notifications</span>
            </div>
            {notifications.length > 0 && (
              <button
                onClick={clearNotifications}
                className="flex items-center gap-1 px-2 py-1 rounded-lg text-xs hover:bg-white/10 cursor-pointer"
                style={{ color: theme.onSurfaceVariant }}
              >
                <Trash2 className="w-3.5 h-3.5" />
                Clear all
              </button>
            )}
          </div>

          <div className="overflow-y-auto flex flex-col gap-2 pr-1">
            {notifications.length === 0 ? (
              <div
                className="py-10 text-center text-xs"
                style={{ color: theme.onSurfaceVariant }}
              >
                All caught up. No notifications.
              </div>
            ) : (
              notifications.map((n) => (
                <div
                  key={n.id}
                  className="p-3 rounded-xl border"
                  style={{
                    borderColor: theme.outline,
                    backgroundColor: theme.darkMode
                      ? 'rgba(255,255,255,0.03)'
                      : 'rgba(15,23,42,0.03)',
                  }}
                >
                  <div className="flex items-center justify-between text-[11px] opacity-65 font-mono">
                    <span>{n.appName}</span>
                    <span>
                      {new Date(n.createdAt).toLocaleTimeString([], {
                        hour: '2-digit',
                        minute: '2-digit',
                      })}
                    </span>
                  </div>
                  <div className="text-xs font-semibold mt-1">{n.title}</div>
                  <div className="text-xs opacity-80 mt-0.5 leading-relaxed">{n.body}</div>
                </div>
              ))
            )}
          </div>
        </aside>
      )}

      {/* OSD Overlay (Volume / Brightness / Profile / Layout) */}
      {osd && (
        <div
          className="fixed bottom-20 left-1/2 -translate-x-1/2 z-50 px-4 py-2.5 onyx-glass-elevated flex items-center gap-3 min-w-56"
          style={{ color: theme.onSurface }}
        >
          {osd.kind === 'volume' && <Volume2 className="w-4 h-4 shrink-0" />}
          {osd.kind === 'brightness' && <SunMedium className="w-4 h-4 shrink-0" />}
          {osd.kind === 'profile' && <Cpu className="w-4 h-4 shrink-0" />}
          {osd.kind === 'keymap' && <Keyboard className="w-4 h-4 shrink-0" />}
          {osd.kind === 'layout' && <LayoutGrid className="w-4 h-4 shrink-0" />}

          <div className="flex-1 min-w-0">
            <div className="flex items-center justify-between text-xs font-medium gap-3">
              <span>{osd.label}</span>
              {osd.value !== undefined && (
                <span className="font-mono tabular-nums">{osd.value}%</span>
              )}
              {osd.detail && (
                <span className="font-mono text-[11px] opacity-80">{osd.detail}</span>
              )}
            </div>
            {osd.value !== undefined && (
              <div className="mt-1.5 h-1.5 w-full rounded-full bg-white/15 overflow-hidden">
                <div
                  className="h-full rounded-full transition-all duration-100"
                  style={{
                    width: `${osd.value}%`,
                    backgroundColor: theme.primary,
                  }}
                />
              </div>
            )}
          </div>
        </div>
      )}
    </>
  );
};

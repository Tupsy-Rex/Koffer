#pragma once
#include <cstdint>
#include "rust/cxx.h"

// Starts QApplication + QML engine. Returns the process exit code.
int32_t koffer_run(bool headless);
// "iconName\ncomment" for a file name, via QMimeDatabase (extension based).
rust::String mime_info(rust::Str file_name, bool is_dir);
// Moves a path to the desktop trash (freedesktop spec). Returns false on failure.
bool move_to_trash(rust::Str path);
// Puts text on the clipboard; when as_urls, each line is a file:// URL and is offered as a file list.
void set_clipboard(rust::Str text, bool as_urls);
// Desktop notification via org.freedesktop.Notifications. `url` (may be empty) is attached as an
// x-kde-urls hint so Plasma shows it as a clickable item. Returns false if no server answered.
bool notify(rust::Str summary, rust::Str body, rust::Str icon, rust::Str url);
// Plasma job tracker (org.kde.JobViewV2): progress for long jobs in the system tray.
// jobview_start returns the view's object path, or "" when no tracker is running.
// Capabilities: cancel + pause/resume. The notification's buttons call `handler(id, action)` on the
// GUI thread: 0 cancel, 1 pause, 2 resume.
rust::String jobview_start(rust::Str title, rust::Str icon, uint64_t id, rust::Fn<void(uint64_t, int32_t)> handler);
// Percent, current file, and time spent / left (empty when unknown), shown under "Details".
void jobview_update(rust::Str path, uint32_t percent, rust::Str file, rust::Str time);
void jobview_speed(rust::Str path, uint64_t bytesPerSecond);
// True when Plasma's job tracker (the notification with a progress bar) is running.
bool jobview_available();
bool grab_window(rust::Str title, rust::Str path);
void jobview_suspend(rust::Str path, bool suspended);
void jobview_finish(rust::Str path, rust::Str error);
// KWallet (org.kde.KWallet via kwalletd6), folder "Koffer Archives", key = archive path.
bool wallet_available();
rust::String wallet_read(rust::Str key);
bool wallet_write(rust::Str key, rust::Str value);
// Local file paths currently on the clipboard, newline separated.
rust::String clipboard_paths();
// Asks the compositor to blur behind the main window (objectName "kofferMain"). No-op without KWindowSystem.
void set_window_blur(bool enabled);
// Drag-out from archives, the way Ark does it: the drag carries only this process's D-Bus name and
// the path of an object implementing org.kde.ark.DndExtract. When the drop lands, Dolphin / the
// desktop (KIO::DropJob) calls extractSelectedFilesTo(dir) and `handler` gets the folder.
// Registers once; returns the unique bus name, or "" without a session bus.
rust::String dnd_register(rust::Fn<void(rust::Str)> handler);
// Self-test helper: calls extractSelectedFilesTo(dir) on our own object over the session bus,
// exactly as KIO would. Asynchronous; returns false if the call could not be sent.
bool dnd_call_self(rust::Str dir);
// "13,9 GiB": a size in the user's locale, the way Dolphin shows it.
rust::String format_size(uint64_t bytes);

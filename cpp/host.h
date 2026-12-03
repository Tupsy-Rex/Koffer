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
rust::String jobview_start(rust::Str title, rust::Str icon);
void jobview_update(rust::Str path, uint32_t percent, rust::Str file);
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

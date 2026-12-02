#pragma once
#include <cstdint>
#include "rust/cxx.h"

// Starts QApplication + QML engine. Returns the process exit code.
int32_t qrar_run(bool headless);
// "iconName\ncomment" for a file name, via QMimeDatabase (extension based).
rust::String mime_info(rust::Str file_name, bool is_dir);
// Moves a path to the desktop trash (freedesktop spec). Returns false on failure.
bool move_to_trash(rust::Str path);
// Puts text on the clipboard; when as_urls, each line is a file:// URL and is offered as a file list.
void set_clipboard(rust::Str text, bool as_urls);
// Local file paths currently on the clipboard, newline separated.
rust::String clipboard_paths();

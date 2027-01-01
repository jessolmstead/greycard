# The folders Settings > About can change

greycard kept its own files in the platform's folders: Settings and presets
under the configuration folder, the library index under local data, caches
and models under the cache folder, and logs under the log folder. A user
whose system drive is small, who keeps data on another drive, or who wants
the library in a synced folder could see where each folder was in Settings >
About, but could not move it. Changing `XDG_CONFIG_HOME` moves them only at
the next start, and on Windows there is no variable to set.

`crates/greycard-folders` now owns the four folders. `folders.json`, in the
default settings folder, records each chosen folder; a folder left at the
default has no entry, so a later change of the default is followed. The
crate also holds the move of a folder's files.

**Changing a folder.** Each About row has **Change...**, which opens the
folder chooser. A chosen folder that is the current folder does nothing;
one that holds the current folder or lies inside it is refused, with the
reason in the note under the rows. Any other folder asks whether to move the
old folder's files there now. **Move** moves them at once and **Leave them**
uses the new folder with the old files left where they are; for Settings, a
copy of `settings.json` goes to the new folder so later changes keep the
user's preferences, and the old file stays. **Use default** appears beside
**Change...** only when the chosen folder differs from the default, and asks
the same question about the default folder.

The question is the `FolderMoveSheet` panel, declared after `SettingsSheet`
so it draws over Settings; Escape and a click outside answer Leave them, and
Return answers Move. While a move runs, the About buttons wait.

**The move.** Move first closes what holds the old files open on the window's
thread: the library's index, watcher, roots file, collections and carrier for
Library; the thumbnail cache and model sessions for Caches; the log file for
Log. It then moves on a thread of its own and saves the choice. Leave them
quiesces the same pieces and points the running editor at the new folder, with
no files moved, apart from the copy of `settings.json` for Settings.

Each kind moves only what greycard keeps in it: the Settings files and
folders, with the unreadable backups of the export queue and saved filters;
the library's index and its side files, with an unreadable archive queue; the
named cache folders; and everything in the Log folder. Looks and profiles move
with Settings on Windows and with Library elsewhere, where they lived before
folders were chosen. `folders.json` is never moved, and neither are the
session's crash note and its lock. A destination that already holds an entry of
the same name stops the whole move before anything moves. Entries are renamed
within a drive and copied and removed across drives. If a move fails partway,
the entries already moved go back, the choice is not saved, and the note says
the files stay in the old folder. A copy left at the destination when removing
the source fails across drives is removed before the error returns. Moving
back moves only the entries that moved, so other files already in the new
folder stay there. If the choice cannot be saved after a move, those entries
move back. If the log cannot be opened at its new folder, the log files go
back.

After the choice is saved, the running editor is pointed at the new folder:
the library's database, roots, collections, stacks, carrier, reader and
indexer; the thumbnail cache and default model store; the log file; or the
settings file, saved filters, preset store, export queue and, on Windows,
looks and profiles. If the new library index does not start, the choice stays
saved and the note says greycard could not use the folder.

## Tests

`greycard-folders` covers reading and writing the choices, dropping a
relative folder with a warning, overlap and same-folder checks, moving each
kind's entries, a log move back that leaves other files in the new folder
alone, a caches move of only the named folders, a missing source folder, a
destination conflict that moves nothing, writing the file whole, and copying a
tree across drives. `leaving_settings_keeps_a_copy_of_the_settings_file_in_the_new_folder`
in `panel::about_folders::tests` covers the Settings file copy.
`the_about_folders_ask_whether_to_move_the_files_now` in
`panel::prefs::tests` covers the four **Change...** buttons, the overlap
refusal, the question's words and destination, Escape closing the question
and leaving Settings open, both answers through the test seam, a canceled
chooser, and **Use default** appearing only for a folder apart from the
default and calling its handler.

## Not done

- **Move**, **Leave them** for Settings, Library, and Caches, and every
  rollback path were not tried in the running editor. On screen, **Use
  default** and the question were checked, and **Leave them** was answered
  for Log: the running editor opened its log at the default folder, the old
  log stayed, and **Use default** went away.
- A move of Settings, Library, or Caches while the editor holds files open
  was not tried on Windows; the library quiesce and log closing were written
  for its file locks.

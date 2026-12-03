# fish completions for koffer
set -l cmds a x l t d

# folders and archive files that start with the current token (keeps a typed "~/" as typed)
function __koffer_archives
    set -l tok (commandline -ct)
    set -l expanded (string replace -r '^~' -- $HOME $tok)
    for f in $expanded*
        set -l shown (string replace -r -- "^$HOME" '~' $f)
        test "$expanded" = "$tok"; and set shown $f
        if test -d $f
            echo $shown/
        else if string match -qri -- '\.(7z|zip|rar|tar|gz|tgz|bz2|tbz2|xz|txz|zst|tzst|cab|iso|jar|wim|cpio|001|sh)$' $f
            echo $shown
        end
    end
end

complete -c koffer -f
# first word: a command-line command, a window option, or a folder/archive to open
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -a a -d "Add files to an archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -a x -d "Extract an archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -a l -d "List an archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -a t -d "Test an archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -a d -d "Delete entries from an archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -l add -d "Open the Add dialog for files"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -l add-to -d "Add files to an archive with default settings"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -l extract -d "Open the Extract dialog"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -l extract-here -d "Extract next to the archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -l extract-subdir -d "Extract into a folder named after the archive"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -l extract-smart -d "Extract here; several top-level items get a folder"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -s h -l help -d "Show help"
complete -c koffer -n "not __fish_seen_subcommand_from $cmds" -F

# options per command
complete -c koffer -n "__fish_seen_subcommand_from $cmds" -s p -r -d "Password"
complete -c koffer -n "__fish_seen_subcommand_from a x t d" -s q -d "Quiet (no progress)"
for level in 0 1 2 3 4 5
    complete -c koffer -n "__fish_seen_subcommand_from a" -o m$level -d "Compression level $level (0 store .. 5 best)"
end
complete -c koffer -n "__fish_seen_subcommand_from a" -s v -r -d "Split into volumes of this size (e.g. 700M)"
complete -c koffer -n "__fish_seen_subcommand_from a" -s x -r -d "Exclude files matching a mask"
complete -c koffer -n "__fish_seen_subcommand_from a" -l delete -d "Move the files to the trash after adding"
complete -c koffer -n "__fish_seen_subcommand_from x" -s y -d "Overwrite existing files"
complete -c koffer -n "__fish_seen_subcommand_from x" -s n -d "Skip existing files (default)"
complete -c koffer -n "__fish_seen_subcommand_from x" -s r -d "Rename new files automatically"
complete -c koffer -n "__fish_seen_subcommand_from l" -l json -d "Machine-readable output"

# arguments: any file for "a", archives (and folders) for the others
complete -c koffer -n "__fish_seen_subcommand_from a" -F
complete -c koffer -n "__fish_seen_subcommand_from x l t d" -a "(__koffer_archives)"

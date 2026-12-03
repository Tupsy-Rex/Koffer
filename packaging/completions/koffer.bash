# bash completion for koffer
_koffer() {
    local cur=${COMP_WORDS[COMP_CWORD]} prev=${COMP_WORDS[COMP_CWORD-1]} cword=$COMP_CWORD
    local cmd=${COMP_WORDS[1]} f
    COMPREPLY=()
    if [[ $cword -eq 1 ]]; then
        if [[ $cur == -* ]]; then
            COMPREPLY=($(compgen -W "--add --add-to --extract --extract-here --extract-subdir --extract-smart --help" -- "$cur"))
        else
            compopt -o filenames 2>/dev/null
            COMPREPLY=($(compgen -W "a x l t d" -- "$cur") $(compgen -f -- "$cur"))
        fi
        return
    fi
    case $prev in -p|-v|-x) return ;; esac
    local opts=""
    case $cmd in
        a) opts="-m0 -m1 -m2 -m3 -m4 -m5 -p -v -x --delete -q" ;;
        x) opts="-p -y -n -r -q" ;;
        l) opts="-p --json" ;;
        t|d) opts="-p -q" ;;
    esac
    if [[ $cur == -* && -n $opts ]]; then
        COMPREPLY=($(compgen -W "$opts" -- "$cur"))
        return
    fi
    compopt -o filenames 2>/dev/null
    case $cmd in
        x|l|t|d|--extract|--extract-here|--extract-subdir|--extract-smart)
            while IFS= read -r f; do
                [[ -d $f || ${f,,} == *.@(7z|zip|rar|tar|gz|tgz|bz2|tbz2|xz|txz|zst|tzst|cab|iso|jar|wim|cpio|001|sh) ]] && COMPREPLY+=("$f")
            done < <(compgen -f -- "$cur")
            ;;
        *) COMPREPLY=($(compgen -f -- "$cur")) ;;
    esac
}
complete -F _koffer koffer

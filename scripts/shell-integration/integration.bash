_parley_bash() {
    if [[ -n "$READLINE_LINE" ]]; then
        READLINE_LINE=$(parley -e "$READLINE_LINE")
        READLINE_POINT=${#READLINE_LINE}
    fi
}
bind -x '"\ee": _parley_bash'
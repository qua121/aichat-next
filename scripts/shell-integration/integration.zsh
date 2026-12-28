_parley_zsh() {
    if [[ -n "$BUFFER" ]]; then
        local _old=$BUFFER
        BUFFER+="⌛"
        zle -I && zle redisplay
        BUFFER=$(parley -e "$_old")
        zle end-of-line
    fi
}
zle -N _parley_zsh
bindkey '\ee' _parley_zsh
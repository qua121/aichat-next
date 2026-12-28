function _parley_fish
    set -l _old (commandline)
    if test -n $_old
        echo -n "⌛"
        commandline -f repaint
        commandline (parley -e $_old)
    end
end
bind \ee _parley_fish
#!/bin/bash
# HERDR REA M08 (S16/S11): SHELL for a sandbox Hub in tests (hub-start with SHELL=<this>). Its core's
# terminals and its login-shell agent check run bash with no profile or rc file (never the person's
# shell files) and a neutral prompt, so screenshots show no user or host names.
# S19 review: an empty HISTFILE keeps what the tests type out of the person's ~/.bash_history (hub-start
# keeps the person's HOME, and an interactive bash saves its history there on exit and trims the file
# to HISTFILESIZE). Empty, not unset: bash sets the default (~/.bash_history) again when it is unset.
export PS1='$ ' PROMPT_COMMAND= HISTFILE=
exec /bin/bash --norc --noprofile "$@"

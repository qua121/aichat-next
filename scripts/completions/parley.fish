complete -c parley -s m -l model -x -a "(parley --list-models)" -d 'Select a LLM model' -r
complete -c parley -l prompt -d 'Use the system prompt'
complete -c parley -s r -l role -x -a "(parley --list-roles)" -d 'Select a role' -r
complete -c parley -s s -l session -x  -a "(parley --list-sessions)" -d 'Start or join a session' -r
complete -c parley -l empty-session -d 'Ensure the session is empty'
complete -c parley -l save-session -d 'Ensure the new conversation is saved to the session'
complete -c parley -s a -l agent -x  -a "(parley --list-agents)" -d 'Start a agent' -r
complete -c parley -l agent-variable -d 'Set agent variables'
complete -c parley -l rag -x  -a"(parley --list-rags)" -d 'Start a RAG' -r
complete -c parley -l rebuild-rag -d 'Rebuild the RAG to sync document changes'
complete -c parley -l macro -x  -a"(parley --list-macros)" -d 'Execute a macro' -r
complete -c parley -l serve -d 'Serve the LLM API and WebAPP'
complete -c parley -s e -l execute -d 'Execute commands in natural language'
complete -c parley -s c -l code -d 'Output code only'
complete -c parley -s f -l file -d 'Include files, directories, or URLs' -r -F
complete -c parley -s S -l no-stream -d 'Turn off stream mode'
complete -c parley -l dry-run -d 'Display the message without sending it'
complete -c parley -l info -d 'Display information'
complete -c parley -l sync-models -d 'Sync models updates'
complete -c parley -l list-models -d 'List all available chat models'
complete -c parley -l list-roles -d 'List all roles'
complete -c parley -l list-sessions -d 'List all sessions'
complete -c parley -l list-agents -d 'List all agents'
complete -c parley -l list-rags -d 'List all RAGs'
complete -c parley -l list-macros -d 'List all macros'
complete -c parley -s h -l help -d 'Print help'
complete -c parley -s V -l version -d 'Print version'

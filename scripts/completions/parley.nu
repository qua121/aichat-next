module completions {

  def "nu-complete parley completions" [] {
    [ "bash" "zsh" "fish" "powershell" "nushell" ]
  }

  def "nu-complete parley model" [] {
    ^parley --list-models |
    | lines 
    | parse "{value}" 
  }

  def "nu-complete parley role" [] {
    ^parley --list-roles |
    | lines 
    | parse "{value}" 
  }

  def "nu-complete parley session" [] {
    ^parley --list-sessions |
    | lines 
    | parse "{value}" 
  }

  def "nu-complete parley agent" [] {
    ^parley --list-agents |
    | lines 
    | parse "{value}" 
  }

  def "nu-complete parley rag" [] {
    ^parley --list-rags |
    | lines 
    | parse "{value}" 
  }

  def "nu-complete parley macro" [] {
    ^parley --list-macros |
    | lines 
    | parse "{value}" 
  }

  export extern parley [
    --model(-m): string@"nu-complete parley model"      # Select a LLM model
    --prompt                                            # Use the system prompt
    --role(-r): string@"nu-complete parley role"        # Select a role
    --session(-s): string@"nu-complete parley session"  # Start or join a session
    --empty-session                                     # Ensure the session is empty
    --save-session                                      # Ensure the new conversation is saved to the session
    --agent(-a): string@"nu-complete parley agent"      # Start a agent
    --agent-variable                                    # Set agent variables
    --rag: string@"nu-complete parley rag"              # Start a RAG
    --rebuild-rag                                       # Rebuild the RAG to sync document changes
    --macro: string@"nu-complete parley macro"          # Execute a macro
    --serve                                             # Serve the LLM API and WebAPP
    --execute(-e)                                       # Execute commands in natural language
    --code(-c)                                          # Output code only
    --file(-f): string                                  # Include files, directories, or URLs
    --no-stream(-S)                                     # Turn off stream mode
    --dry-run                                           # Display the message without sending it
    --info                                              # Display information
    --sync-models                                       # Sync models updates
    --list-models                                       # List all available chat models
    --list-roles                                        # List all roles
    --list-sessions                                     # List all sessions
    --list-agents                                       # List all agents
    --list-rags                                         # List all RAGs
    --list-macros                                       # List all macros
    ...text: string                                     # Input text
    --help(-h)                                          # Print help
    --version(-V)                                       # Print version
  ]

}

export use completions *

# Diagrams

md renders [Mermaid](https://mermaid.js.org) diagrams natively — no browser needed.

```mermaid
flowchart LR
    A[Write markdown] --> B{Has diagrams?}
    B -->|Yes| C[Render with Mermaid]
    B -->|No| D[Plain preview]
    C --> E[Done]
    D --> E
```

```mermaid
sequenceDiagram
    participant U as User
    participant M as md
    U->>M: Open notes.md
    M-->>U: Rendered preview
    U->>M: Edit a diagram
    M-->>U: Live update
```

```mermaid
pie title Time spent
    "Writing" : 60
    "Diagrams" : 25
    "Formatting" : 15
```

A broken diagram shows the error and keeps its source:

```mermaid
flowchart LR
    A -->
```

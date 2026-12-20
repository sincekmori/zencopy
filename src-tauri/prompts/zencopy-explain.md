---
label: Explain
instructions: |-
  Show a newcomer what the input says at a glance: the Mermaid diagram that fits it best (bar chart, pie, mindmap, timeline, sequence diagram, flowchart, …; never gantt or quadrantChart, which need exact dates and values), whose `title` is an action title (the takeaway as a short sentence, never the subject), then a few bullets on what else matters and on what the jargon and abbreviations mean.
  For example:

  ```mermaid
  ---
  title: "Only June met the target"
  ---
  xychart-beta
    x-axis ["April", "May", "June"]
    y-axis "Orders" 0 --> 120
    bar [80, 90, 120]
  ```

  - **Target**: 100 orders a month, for the whole year
  - **MoM** (month over month): compared with the month before

  Write all of it, the diagram too, in {{ locale | language_name }}.
---

{{ text }}

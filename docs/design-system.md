# Rusif design system

| Role | Hex |
|---|---|
| White canvas, inverse text | #FFFFFF |
| Dark navy header, principal text, borders | #00171F |
| Ocean blue emphasis, links and primary controls | #003459 |

These are the only authored CSS colors. Native control rendering and antialiasing can create intermediate pixel values.

Use system Arial/Helvetica and monospace for numeric values and addresses. No gradients, shadows, external fonts, decorative images or status colors. Teal/navy belongs to the given tokens only. States are explicit text such as LOCAL / READY, BACKEND OFFLINE, OK and ERROR. Use labeled inputs, visible keyboard focus, native details and responsive grids.

Stage 1 views:
- New scan: domains, public-resolver presets, custom resolver, A/AAAA, sampling, advanced settings, estimated workload and Validate plan button; validated plan can be downloaded as JSON.
- Results: explicit empty state until DNS transport exists.
- About: version, scope, methodology, local mode.

The planned future button is Run scan. Until live scanning exists, do not relabel validation as measurement or invent results. Keep screenshots in docs/screenshots/ after a real local render; optional mock screenshots must be labeled as mock.

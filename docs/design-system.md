# Design system

| Role | Hex |
|---|---|
| White canvas, inverse text | #FFFFFF |
| Dark navy header, principal text, borders | #00171F |
| Ocean blue emphasis, links and primary controls | #003459 |

These are the only authored CSS colors. Native controls and antialiasing
can produce intermediate pixel values. Use system Arial/Helvetica and
monospace for measured values. No external fonts or frontend build system.

## Views

- **New scan:** labelled inputs, resolver settings, workload estimate,
  advanced settings, validation and explicit Run scan.
- **Results:** planned/completed coverage, latency and outcome metrics,
  comparison and raw samples, JSON and CSV downloads.
- **About:** scope, methodology, local execution and release version.

Status is represented in text as well as layout. Controls expose visible
keyboard focus; skip link, native details and responsive tables support
keyboard workflows. Wide result tables scroll inside their own containers.

The QA suite checks 1440, 768 and 390 CSS-pixel layouts, keyboard access
and recovery. This is targeted testing rather than comprehensive
accessibility certification or cross-browser coverage. See the
[actual gallery](screenshots/README.md).

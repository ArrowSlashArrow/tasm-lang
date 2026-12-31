---
label: Edge cases
---

# Documented edge cases in trigger logic
This page contains a collection of known edge cases in TASM that can be frustrating to detect or deal with.

## Currently known edge cases
| Edge case | Description |
|---|---|
| [Multiple routine spawns](01-multiple-routine-spawns.md) | GD ignores some spawns and instant compares when they repeat in one tick. The exact rule, and when `noremap:true` helps. |
| [Group literals in the routine range](02-group-literals-and-routine-groups.md) | A group literal such as `g3` can end up shared with a routine, and which routine depends on the library routines a program uses. |
| [High itemmod values](03-high-modifiers.md) | Since GD 2.2091, modifiers (number operands, `itemmod`, `lmod`, `rmod`) larger than 1e9 in magnitude act as exactly ±1e9. |
| [Counter overflow](04-counter-overflow.md) | Counters don't wrap around on overflow, and the value they get instead depends on the device's processor (x86_64 or ARM). |
| [Double-precision timers](05-timers-are-f64.md) | Timers store a double-precision float under specific conditions. |

---
label: Edge case 2. Group literals in the routine range
order: 899
---

# Group literals that collide with routine groups
The compiler gives every routine a group, counting up from 1 (or from `--group-offset` + 1). It doesn't look at the group literals in your program (`g3`, or an alias of one) when it does this. If a literal falls inside the range of routine groups, a routine and your own objects end up sharing a group, and every instruction that targets one of them targets both.

## Sample program
`main.tasm` hides a lamp made of blocks that have group 3 in the editor, and uses a small library:

```nasm main.tasm
_init:
    import tools
    alias LAMP, g3          ; the lamp's blocks have group 3 in the editor

_start:
    toggleoff LAMP
    spawn tools::blink
```

```nasm tools.tasm
; a small library: only `blink` and `toggle` are used by main.tasm
reset:
    mov c1, 0

blink:
    spawn toggle | ordered:false delay:0

unused:
    mov c2, 2

toggle:
    mul c1, -1
    add c1, 1
```

`tasmc main.tasm --no-export -l` shows which groups the routines got:

```
_start: (1)
    TOGGLEOFF Group(3) |
    SPAWN Group(2) |
<path>\tools.tasm::blink: (2)
    SPAWN Group(3) | ...
<path>\tools.tasm::toggle: (3)
    ...
Using groups 1 - 3
```

`tools::toggle` has group 3, just like the lamp. `toggleoff LAMP` hides the lamp, but it also turns off the triggers of `toggle`, so `blink` no longer does anything.

## Why it is easy to miss
Only the routines that a program actually uses get a group, and they get consecutive groups. The routines of an imported module that are never referenced (`reset` and `unused` above) don't take up any. So the group of a library routine depends on which *other* library routines are linked:

- If `main.tasm` spawned only `tools::toggle`, then `toggle` would get group 2, and `g3` would be free.
- Adding `spawn tools::blink` moves `toggle` up to group 3, onto the lamp.

A literal that worked can start colliding when you call one more library function, or when a library you import gains a routine. Nothing warns you about it.

Two more kinds of IDs aren't checked either:
- **Compare helper groups.** Spawn compares, forks, `srand` and `frand` use extra groups that come right after the last routine group, and aren't included in `Using groups X - Y` (see [Group usage](../../index.md#35-group-usage)).
- **Remaps.** A remap swaps *every* kind of ID, so `remap: {3 = 500}` written for counter 3 also redirects group 3 inside the spawned routine.

## The fix
Keep your own group IDs out of the range that routines use:

- **Use high IDs** for your own objects, like `g500` in [chapter 8](../08-the-level.md#87-level-objects), well above the number of groups the program needs.
- **Or compile with `--group-offset N`.** Routines (and compare helpers) then start at group N + 1, so groups 1 to N are yours. With `tasmc main.tasm --group-offset 10`, the routines above get groups 11 to 13 and `g3` stays the lamp's.

To check a program, compile it with `-l` and compare the routine groups with the group literals that it uses.

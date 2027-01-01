---
label: 1. Multiple routine spawns
order: 900
---

# Multiple routine spawns in the same tick
Calling a routine several times in one tick is one of the best ways to make a program fast. But GD silently ignores some of those calls, and it isn't obvious which ones. This page describes the exact rule, how to avoid the problem, and the tests that the rule is based on.

**In short:** if a routine is called several times in one tick and spawns anything itself, give every call `noremap:true` and a remap. Don't repeat the routine that makes those calls in the same tick.

## The rule
> A spawn trigger is ignored if **that same trigger** already fired in this tick with the same **remap origin**.

The **remap origin** is the first spawn in the call chain that applied a remap:

| Spawn | Remap origin inside the spawned routine |
|---|---|
| No `remap` | The same as in the caller (none, if the caller has none) |
| `remap`, and the caller has no origin | This spawn |
| `remap`, and the caller already has an origin | The caller's origin. **It doesn't change** |
| `noremap:true` | None |
| `noremap:true` with a `remap` | This spawn |

Some consequences are easy to get wrong:

- **It is about the trigger, not the routine that it spawns.** Three `spawn` lines that call the same routine are three triggers, so all of them run. One `spawn` line in a routine that runs three times is a single trigger that fires three times.
- **The contents of a remap don't matter.** Two spawns with identical remaps are still two different origins.
- **Later remaps don't help.** They still swap IDs as usual, but they don't change the origin.
- **Instant compares follow the rule too** (`ise`, `ifg`, ...), since they also spawn routines.
- **A spawn with `noremap:true` runs at most once per tick.** It always fires without an origin, so its repeats can't be told apart.
- **Item edits are never ignored.** `mov`, `add` and the other arithmetic instructions run every time.
- **Every tick starts fresh.** The same trigger can fire again in a later tick.

## Repeated calls without a remap
```nasm repeat.tasm
_start:
    spawn helper            | ordered:false delay:0
    spawn helper            | ordered:false delay:0
    spawn helper            | ordered:false delay:0

helper:
    add c1, 1
    spawn helper2           | ordered:false delay:0

helper2:
    add c2, 1
```
With `--unordered-start`, all of this happens in one tick. The result is `c1 = 3`, but `c2 = 1`:

- The three `spawn helper` lines are different triggers, so `helper` runs three times.
- `spawn helper2` is one trigger. It fires three times without a remap origin, so only the first one counts.

This is why the problem is easy to miss: `helper` works on its own, and stops working when it calls something else. A function from the standard library often does.

## Telling the calls apart with remaps
A remap gives each call its own origin. It doesn't have to do anything useful, so an ID that nothing uses is enough:
```nasm remaps.tasm
_start:
    spawn helper            | ordered:false delay:0 remap: {1000 = 1001}
    spawn helper            | ordered:false delay:0 remap: {1000 = 1002}
    spawn helper            | ordered:false delay:0 remap: {1000 = 1003}

helper:
    add c1, 1
    spawn helper2           | ordered:false delay:0

helper2:
    add c2, 1
```
Now `c1 = 3` and `c2 = 3`. Calls that pass their arguments through remaps get this for free.

## When the caller was remapped as well
The same calls break again if the routine that makes them already has a remap origin:
```nasm inherited.tasm
_start:
    spawn multiple_calls    | ordered:false delay:0 remap: {2000 = 2001}

multiple_calls:
    spawn helper            | ordered:false delay:0 remap: {1000 = 1001}
    spawn helper            | ordered:false delay:0 remap: {1000 = 1002}
    spawn helper            | ordered:false delay:0 remap: {1000 = 1003}

helper:
    add c1, 1
    spawn helper2           | ordered:false delay:0

helper2:
    add c2, 1
```
The origin of everything below `multiple_calls` is the spawn in `_start`, so the remaps on the `helper` calls no longer tell them apart. The result is `c1 = 3` and `c2 = 1`.

A routine can therefore work in one program and fail in another, depending on how it is called.

## The fix
Add `noremap:true` to the repeated calls, and keep their remaps:
```nasm fixed.tasm
_start:
    spawn multiple_calls    | ordered:false delay:0 remap: {2000 = 2001}

multiple_calls:
    spawn helper            | ordered:false delay:0 noremap:true remap: {1000 = 1001}
    spawn helper            | ordered:false delay:0 noremap:true remap: {1000 = 1002}
    spawn helper            | ordered:false delay:0 noremap:true remap: {1000 = 1003}

helper:
    add c1, 1
    spawn helper2           | ordered:false delay:0

helper2:
    add c2, 1
```
`noremap:true` clears the inherited origin, and the remap sets a new one. The result is `c1 = 3` and `c2 = 3`, whether or not `multiple_calls` was called with a remap.

> [!WARNING]
> `noremap:true` also drops the inherited remaps themselves, so `helper` no longer sees the arguments that `multiple_calls` received through a remap. Copy those into other items first, and use them in the remap of the call.

### When both levels repeat
The fix only covers one level of repetition. If `multiple_calls` itself runs twice in a tick, its `noremap:true` spawns are ignored the second time:
```nasm both_levels.tasm
_start:
    spawn multiple_calls    | ordered:false delay:0 remap: {2000 = 2001}
    spawn multiple_calls    | ordered:false delay:0 remap: {2000 = 2002}

multiple_calls:
    spawn helper            | ordered:false delay:0 noremap:true remap: {1000 = 1001}
    spawn helper            | ordered:false delay:0 noremap:true remap: {1000 = 1002}
    spawn helper            | ordered:false delay:0 noremap:true remap: {1000 = 1003}

helper:
    add c1, 1
    spawn helper2           | ordered:false delay:0

helper2:
    add c2, 1
```
This gives `c1 = 3` and `c2 = 3` instead of 6. Without `noremap:true` it would be `c1 = 6` and `c2 = 2`. Remaps can't solve this case. Either put the calls of `multiple_calls` in different ticks, or copy the instructions of `helper2` into `helper`, so that `helper` spawns nothing.

### `noremap:true` in the wrong place
On the outer calls, `noremap:true` makes them distinct. On a spawn *inside* the helper, it does the opposite:
```nasm wrong_place.tasm
_start:
    spawn helper            | ordered:false delay:0 remap: {1000 = 1001}
    spawn helper            | ordered:false delay:0 remap: {1000 = 1002}
    spawn helper            | ordered:false delay:0 remap: {1000 = 1003}

helper:
    add c1, 1
    spawn helper2           | ordered:false delay:0 noremap:true

helper2:
    add c2, 1
```
`spawn helper2` drops the origin that told the three calls apart. The result is `c1 = 3` and `c2 = 1`.

## A real example: `memcpy`
`mem_13bit::memcpy` calls `mem` twice in each tick, once to read a value and once to write it:
```nasm
    spawn mem               | ordered:false delay:0 remap: { mem_end = cread }
    ; ...
    spawn mem               | ordered:false delay:0 remap: { mem_end = cwrite }
```
Called normally, the two remaps are two origins, and it works. Called with a remap, or from a routine that has an origin, both calls share that origin. The triggers inside `mem` already fired for the read, so GD ignores them for the write, and nothing is copied. This was confirmed in GD: copying `11 22 33` gives `11 22 33` without a remap on the `memcpy` call, and `0 0 0` with one.

Until `memcpy` uses `noremap:true` itself, call it without a remap, or with `noremap:true` alone.

## How to check a routine
For each spawn or instant compare that can fire more than once in a tick:

1. Follow the calls outwards from it, until you reach a `noremap:true` or `_start`.
2. The outermost remap on that path is its origin.
3. If two of the calls have the same origin, or have none, only the first one runs. A spawn that has `noremap:true` itself never has an origin.

When you write a library, assume that your routines are called with a remap. If a routine can only be called once per tick, say so in its documentation.

## How this was tested
The rule comes from levels that were run in GD on 2026-12-30. Each test makes three calls in one tick, and counts how often every routine in the chain ran. A routine written as `A > B > C` spawns the next one, and `C` spawns nothing.

| Calls | Remaps | Ran |
|---|---|---|
| `A` | none | A 3 |
| `A` | the same on each call | A 3 |
| `A > B` | none | A 3, **B 1** |
| `A > B` | the same on each call | A 3, B 3 |
| `A > B` | different on each call | A 3, B 3 |
| `A > B` | different on each call, without `delay:0` | A 3, B 3 |
| `A > B`, `A` is called twice, with another routine in between | none | A 2, **B 1** |
| `A > B > C` | different on each call | A 3, B 3, C 3 |
| `A > B > C` | different on each call, and another one on `B` | A 3, B 3, C 3 |
| `A > B > C` | different on each call with `noremap:true` | A 3, B 3, C 3 |
| `A > B > C` | different on each call, `noremap:true` and a remap on `B` | A 3, **B 1, C 1** |
| `A > B`, `B` spawned by `isg` | none | A 3, **B 1** |
| `A > B`, `B` spawned by `isg` | different on each call | A 3, B 3 |
| `A > B`, about 2 ticks between the calls | none | A 3, B 3 |

With a caller that was itself spawned with a remap:

| Calls | Remaps | Ran |
|---|---|---|
| `A > B` | none | A 3, **B 1** |
| `A > B` | the same on each call | A 3, **B 1** |
| `A > B` | different on each call | A 3, **B 1** |
| `A > B > C` | different on each call, and another one on `B` | A 3, **B 1, C 1** |
| `A > B > C` | the same, with `noremap:true` on each call of `A` | A 3, B 3, C 3 |

The same levels also showed that:
- a 0-tick call runs in place, before the caller's next instruction, also when calls are nested;
- a routine can be spawned again by another `spawn` while an earlier copy of it is still waiting.

A simulation of the rule gives all of these results. It also agrees with `tests/sha256.tasm`, which nests remapped calls and works in GD.

**Not tested in GD yet:** the "both levels repeat" example, which follows from the rule; whether random spawns (`srand`, `frand`, ...) and regular compares (`se`, `fe`, ...) follow the same rule, and what happens when a `spawn` line starts a routine again while the copy that *it* started earlier is still waiting. Assume that the rule applies to random spawns and regular compares, and don't rely on the last case.

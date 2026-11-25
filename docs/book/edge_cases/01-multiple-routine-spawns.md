---
label: Edge case 1. Multiple routine spawns
order: 900
---

# Multiple routine spawns in the same tick
Spawning the same routine in multiple ticks is a very useful mechanic that has great potential for speed optimization. It is a very powerful technique, though it is extremely error prone.

## Sample program
Below is a sample program which spawns a helper routine multiple times in a single tick:
```nasm sample.tasm
_start:
    spawn multiple_calls    | ordered:false

multiple_calls:
    spawn helper            | ordered:false remap: {1000 = 1001}
    spawn helper            | ordered:false remap: {1000 = 1002}
    spawn helper            | ordered:false remap: {1000 = 1003}
    spawn helper            | ordered:false remap: {1000 = 1004}
    spawn helper            | ordered:false remap: {1000 = 1005}

helper:
    add c1, 1
```
This program will call `helper` five times, and increment the value of `c1` five times, resulting in 5 being stored in `c1`.

## Introducing subsequent routine calls
While this is perfectly functional as-is, problems may occur if `helper` spawns more routines in its own execution. 

If `helper` is modified to call another routine:
```nasm
helper:
    spawn helper2           | ordered:false

helper2:
    ; do something here
```
... then `helper2` will not execute multiple times given the current setup.

This is a big problem, since, in a real usage case, `helper` is probably a function from the stdlib or from a utilities library that calls other functions under the hood.

## The fix
To repeatedly call a routine in one tick, the caller of the helper must use `noremap:true` when calling:
```nasm 
multiple_calls:
    spawn helper             | ordered:false remap: {1000 = 1001} noremap:true
    spawn helper             | ordered:false remap: {1000 = 1002} noremap:true
    spawn helper             | ordered:false remap: {1000 = 1003} noremap:true
    spawn helper             | ordered:false remap: {1000 = 1004} noremap:true
    spawn helper             | ordered:false remap: {1000 = 1005} noremap:true
```
This option corresponds to the "Reset Remap" option in spawn triggers, and will let this routine call `helper` multiple times - note that `dummy` is remapped to `helper` when calling.

It is important to note that this method **resets** any previously applied remaps when calling a routine multiple times, which means that any remaps carried by the caller are not present when calling the helper.
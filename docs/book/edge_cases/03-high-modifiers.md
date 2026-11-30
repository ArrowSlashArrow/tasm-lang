---
label: Edge case 3. High itemmod values
order: 898
---

# High itemmod values are not read properly by GD
Since GD 2.2091, the modifier of an Item Edit or Item Compare trigger is capped at ±1,000,000,000 when GD loads the level. Anything larger in magnitude acts as exactly ±1,000,000,000. The modifier is still a float, so small and fractional modifiers are not affected.

This applies to every number that ends up as a modifier:
- the number operand of an arithmetic instruction (`mov c1, 5000000000`, `div t1, 4294967296`),
- `itemmod`,
- the number operand of a compare (`se done, c1, 2000000000`),
- `lmod` and `rmod`.

Item values are not capped. A counter still holds any 32-bit integer, and arithmetic between items is still exact.

## Sample program
A common trick turns a counter into a boolean: dividing by 2^32 maps every positive 32-bit integer into (0, 1), so `ceil` gives 1 for a positive number and 0 otherwise.

```nasm sample.tasm
_init:
    display c2

_start:
    ; c1 = 2000000000. `mov c1, 2000000000` would set c1 to 1000000000, so it is loaded in parts
    mov c1, 30517
    mul c1, 65536
    add c1, 37888
    mov c2, 0
    add c2, c1      | itemmod:4294967296 divmod:true finmode:ceil   ; c2 = c1 > 0
```

In GD 2.2091 this shows `2`, not `1`. The modifier acts as 1,000,000,000, so `c1 / 1e9` is 2, and `ceil(2)` is 2. Any `c1` up to 1,000,000,000 still gives the right answer, which makes the bug easy to miss when testing with small numbers.

## Why it is easy to miss
- **The program compiles, and it worked in GD 2.2082.** Levels made for older versions of GD silently change behaviour.
- **The error can be tiny.** Precise constants are often loaded as a main part plus a small correction: `mov t1, k | itemmod:8388608 divmod:true` followed by `add t1, k2 | itemmod:140737488355328 divmod:true` (2^47). With the cap, the correction is divided by 1e9 instead of 2^47, so it is about 140,000 times too big. For π/2 in the standard library's `atan`, that made results about 0.006 too small: `atan(1)` showed 0.78 instead of 0.79.
- **It can depend on the input.** In the boolean trick above, only inputs above 1e9 give a wrong result. In a range reduction such as `x mod 2π`, the error grows with `x`: in the standard library's `sin`, `sin(1)` was still right while `sin(100)` was off by 0.3.

`tasmc` warns about every modifier above 1e9 (warning E0048, `tasmc -e 48`), and the language server shows the same warning in the editor.

## The fix
Keep every modifier within ±1,000,000,000 by doing the operation in steps:

- **Divide or multiply in steps.** For a result that is assigned (`mov`, or three-operand `mul`/`div`), divide again afterwards: `| itemmod:4294967296 divmod:true` becomes `| itemmod:65536 divmod:true` followed by `div x, 65536`. For an operation that adds to its target, compute the term in a separate item first.
- **Use powers of two up to 2^29** (536,870,912) as the steps. They are exact as 32-bit floats; 2^30 and above are over the cap.
- **For booleans, round twice.** `ceil(x / 1e9)` is between -2 and 3 for any 32-bit integer `x`. It is positive exactly when `x` is, so a second `ceil(... / 4)` turns it into 0 or 1:

```nasm
    mov c2, 0
    add c2, c1      | itemmod:1000000000 divmod:true finmode:ceil   ; -2 to 3, positive if c1 > 0
    mov c2, c2      | itemmod:4 divmod:true finmode:ceil            ; 0 or 1
```

The standard library (`math`, `bits` and `compare`) uses these patterns, so its routines don't depend on modifiers above 1e9.

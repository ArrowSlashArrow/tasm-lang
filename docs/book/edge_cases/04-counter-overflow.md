---
label: Edge case 4. Counter overflow
order: 897
---

# Overflowing a counter depends on the device
A counter holds a 32-bit integer, from -2,147,483,648 to 2,147,483,647. When an instruction produces a result outside of that range, the counter does **not** wrap around like an integer in most programming languages. GD computes the result as a floating point number and converts it to a 32-bit integer, and what that conversion gives for an out-of-range number depends on the processor of the device running the level:

| Result | x86_64 (most Windows PCs) | ARM (Apple silicon Macs, most phones) |
|---|---|---|
| Above 2,147,483,647 | -2,147,483,648 | 2,147,483,647 |
| Below -2,147,483,648 | -2,147,483,648 | -2,147,483,648 |

On x86_64, every overflow gives -2,147,483,648. On ARM, the result is clamped to the nearest limit. Only the value written to the counter is converted: values computed along the way (such as `c2 * 3` in `add c1, c2 | itemmod:3`) may leave the 32-bit range, as long as the final result fits.

## Sample program
```nasm sample.tasm
_init:
    display c1

_start:
    mov c1, 32767
    mul c1, 65536
    add c1, 65535       ; c1 = 2147483647, the largest counter value
    add c1, 1           ; overflows
    fldiv c1, 65536     ; make the result small enough to display
```

A wrapping 32-bit integer would end up at -2,147,483,648, which shows `-32768`. GD shows `-32768` on x86_64 and `32767` on ARM, where `c1` was clamped to 2,147,483,647.

## Why it is easy to miss
- **It looks like wrapping on x86_64.** Overflowing by exactly 1, as above, gives the same result as a wrapping integer would. Overflowing by more doesn't: `2147483647 + 2` wraps to -2,147,483,647, but GD gives -2,147,483,648.
- **The program works on the device it was tested on.** A level tested on a Windows PC can behave differently on a phone or a Mac, and the other way around.
- **Negative overflows agree.** Both kinds of processor give -2,147,483,648 for a result below the range, so testing only negative overflows hides the difference.

The compiler can't warn about this, because whether an instruction overflows depends on the values in the counters while the level runs.

## The fix
Don't rely on what an overflow does:

- **Keep results in range.** Check the operands before an operation that could overflow, or rearrange the computation. For example, the standard library computes `a | b` as `a + (b - (a & b))` instead of `(a + b) - (a & b)`, so no intermediate result is ever stored outside of the range.
- **For wrapping arithmetic, use 16-bit halves.** Store a 32-bit value as two counters, `hi` and `lo`, each from 0 to 65535. Add the halves separately, move the carry from `lo` into `hi`, and drop the carry out of `hi`. Every value stays far from the limits, so the result is the same on every device. `tests/sha256.tasm` works this way.
- **For shifts that wrap,** use `bits::raw_shift_left` and the other `raw_shift_*` routines. They give the result a wrapping 32-bit integer would have, without overflowing internally.

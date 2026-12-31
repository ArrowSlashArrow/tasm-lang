---
label: 5. Double-precision timers
order: 896
---

# How a timer really works
Timers are stored as double-precision floats - a 64-bit, IEEE-754 float, but a timer isn't always set as a double-precision float (what will be referred to as an `f64` from here onwards).

> [!NOTE]
> Code snippets here are reconstructed from the original GD binary and written in Rust.

There are two man ways to change a timer's value:
## 1. Item Edit trigger
When a timer is targeted with an item edit trigger, the following code is ran:

Note: The below code is abbreviated for legibility reasons.
```rs
pub fn activate_item_edit(&mut self, trigger: &Trigger, edit: &ItemTrigger) {
    let base = &trigger.base;
    let target_type = /* get target item type */;

    // get items
    let first = self.item_value(edit.type1, base.item1);        // left-hand operand
    let second = self.item_value(edit.type2, base.item2);       // right-hand operand
    let old = self.item_value(target_type, base.target);        // current value of target item
    let modifier = f64::from(three_decimals(edit.modifier1));   // item modifier

    // get arithmetic operators
    let join = Operator::from_raw(edit.operator2.max(1));
    let modifier_op = Operator::from_raw(edit.modifier_operator.max(3));      

    // IMPORTANT: The value of an operation is always returned as `f64`.
    let mut value = match (first, second) {
        (Some(first), Some(second)) => apply(modifier_op, apply(join, first, second), modifier),
        (Some(item), None) | (None, Some(item)) => apply(modifier_op, item, modifier),
        (None, None) => modifier,
    };

    // Apply sign and round modes here
    // IMPORTANT: `sign` and `round` both return f64.
    value = sign(round(value, edit.round1), edit.sign1);
    if edit.combining_operator != 0 { value = apply(Operator::from_raw(edit.combining_operator), old, value); }
    value = sign(round(value, edit.round2), edit.sign2);

    // At this point, the computation has been completed, and we have to write the value to the target item.
    // Keep in mind, that `value` is still an `f64` - a double precision float.

    match target_type {
        1 => { /* set a counter's value */ }
        2 => self.effects.set_time(base.target, value),     // IMPORTANT: We set the value of a timer here.
        3 => { /* set POINTS value */ }
        _ => {}
    }
}
```
Notice that all steps here use `f64`. This type is convenient because it can store both `i32` (integers) and `f32` (regular floats) in one type without losing any digits.

We can take advantage of this by noticing that a timer is actually an `f64`:
```rs
/// One timer (`TimerItem`).
#[derive(Debug, Clone, PartialEq)]
pub struct Timer {
    pub time: f64,      // currently stored value
    /* other info, such as speed and ignore timewarp */
}
```

This means that it is possible to store an `f64` in a timer without any precision loss, if `self.effects.set_time` allows us to.

Timers are stored in a `Timers` struct, a list of `Timer`s. This list starts out as empty, and gets populated once timers get a value (with `set_time`).

> [!NOTE]
> The game uses a libc++ `unordered_map`, which puts a new entry in front of
> the others unless its bucket is taken. Timers that finish in the same step
> therefore fire in reverse order of creation. This list does the same, but
> it does not copy what bucket collisions and rehashing do to the order.

Below we can see the function:
```rs
pub fn set_time(&mut self, timer_id: i32, time: f64) {
    // clamp the given time to a range: [-9,999,999, 9,999,999]
    let time = time.clamp(-LIMIT, LIMIT);
    // clamp the ID of the timer to a range: [0, 9999]
    let id = clamp_id(timer_id);    
    
    // IMPORTANT: A timer can be assigned the exact time value without any rounding here.
    // This happens if `self.timers` has an entry for this timer's ID,
    // which happens if a timer has been given a value.
    if let Some(registered_timer) = self.timers.get_mut(id) {
        registered_timer.time = time;   // set the *exact* time
        return;
    }
    
    self.start_timer(id, StartTimer { 
        time,
        stop_time: 0.0,
        // ... the rest are default "fasly" values 
    });
}
```

Importantly, this function calls `self.start_timer` if the timer has not yet been given a value.
This function does *not* give the timer a `f32`:
```rs
pub fn start_timer(&mut self, id: i32, start: StartTimer) {
    // This branch will never be ran, because it would require that this timer
    // has been given a value. If this function has been called from `set_time`,
    // that is not the case.
    if let Some(timer) = self.timers.get_mut(id) { /* ... */ }

    // So, we start a new timer
    self.timers.insert_new(
        id,
        Timer {
            time: f64::from(start.time as f32),
            stop_time: f64::from(start.stop_time as f32),
            paused: false,
            // ... the rest of the settings are imported from `start`
        },
    );
}
```

### How do I store a double precision float?
To store an `f64` in a timer, it is required that the timer has had a value assigned to it before. To ensure a correct value in your calculation, make sure to prep the timer by assigning it some junk value before doing anything else.

## 2. Time trigger
A Time trigger is activated with this function:
```rs
pub fn run_timer(&mut self, trigger: &Trigger, timer: &TimerTrigger, keys: &[i32]) {
    let timer_id = trigger.base.item1;
    match trigger.object_id {
        ids::TIME => self.effects.start_timer(
            timer_id,
            StartTimer {
                time: timer.start_time,             // this is an f64
                stop_time: timer.target_time,       // this is an f64
                /* options from the time trigger */
            },
        ), 
        /* time event and time control here */
    }
}
```

Note that a time trigger activates a timer through that same function `start_timer`, which rounds to f32 first.

A value set in a time trigger will never be a precise `f64`.

## Un-registering a timer
Timers can be removed from the `self.timers` list if one of two things happen:
1. A new attempt is started while the timer is not persistent
2. A specific time trigger + stop trigger combo:
    - A time trigger that starts some timer with a control ID `c`.
    - A stop trigger in `stop` mode that targets ID `c` with `Use control ID` enabled
        - This trigger must be activated before another time trigger with a different control ID takes ownership of the timer in question.

Once a timer is unregistered, it must be given a junk value before storing an f64 value.
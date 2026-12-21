use super::*;

impl App {
    pub(super) fn schedule(&mut self, after: Duration, task: Task) {
        if enqueue(&mut self.tasks, Instant::now() + after, task) {
            self.arm_tasks();
        }
    }
    pub(super) fn arm_tasks(&self) {
        unsafe {
            if let Some((deadline, _)) = self.tasks.last() {
                let delay = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(1, u32::MAX as u128) as u32;
                SetTimer(Some(self.hwnd), TIMER_TASKS, delay, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_TASKS);
            }
        }
    }

    pub(super) fn mark_store_dirty(&mut self) {
        self.store_dirty = true;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SAVE, 1500, None);
        }
    }

    pub(super) fn run_tasks(&mut self) {
        let now = Instant::now();
        while self.tasks.last().is_some_and(|(t, _)| *t <= now) {
            let Some((_, task)) = self.tasks.pop() else {
                break;
            };
            match task {
                Task::Restore(k, tries) => self.restore(hwnd_from(k), tries),
                Task::Guard(k) => self.guard(k),
                Task::TuneBorder(k) => {
                    let h = hwnd_from(k);
                    if self.snapped.contains_key(&k)
                        && self.seamless_wanted()
                        && win::is_window(h)
                        && let Some(c) = win::edge_color(h)
                    {
                        win::set_border_color(h, Some(c));
                    }
                }
                Task::AdoptWindowsSnap(k, original, tries) => {
                    self.adopt_windows_snap(hwnd_from(k), original, tries)
                }
            }
        }
        self.arm_tasks();
    }
}
// Keep the earliest deadline at the end so due tasks pop without reallocating.
fn enqueue(tasks: &mut Vec<(Instant, Task)>, deadline: Instant, task: Task) -> bool {
    let index = tasks.partition_point(|(t, _)| *t > deadline);
    let first = index == tasks.len();
    tasks.insert(index, (deadline, task));
    first
}

#[test]
fn bursts_keep_the_first_deadline_and_fifo_order() {
    let now = Instant::now();
    let mut tasks = vec![];
    assert!(enqueue(&mut tasks, now, Task::Guard(1)));
    for n in 2..=1000 {
        assert!(!enqueue(
            &mut tasks,
            now + Duration::from_millis(50),
            Task::Guard(n)
        ));
    }
    for expected in 1..=1000 {
        assert!(matches!(tasks.pop(),Some((_,Task::Guard(k))) if k==expected));
    }
}

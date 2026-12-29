/** In-flight Tasks writes and an in-progress drag, so a live poll can wait. */

let writes = 0;
let dragging = false;
const listeners = new Set<() => void>();

function notify(): void {
  for (const listener of listeners) {
    listener();
  }
}

export function beginTaskWrite(): void {
  writes += 1;
}

export function endTaskWrite(): void {
  writes = Math.max(0, writes - 1);
  if (writes === 0) {
    notify();
  }
}

export function taskWritesInFlight(): boolean {
  return writes > 0;
}

export function setTaskDragging(next: boolean): void {
  if (dragging === next) {
    return;
  }
  dragging = next;
  if (!dragging) {
    notify();
  }
}

export function taskDragInProgress(): boolean {
  return dragging;
}

export function taskLiveHold(): boolean {
  return dragging || writes > 0;
}

/** Fires when a drag ends or the last in-flight write settles. */
export function onTaskLiveHoldRelease(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function resetTaskLiveSyncForTests(): void {
  writes = 0;
  dragging = false;
  listeners.clear();
}

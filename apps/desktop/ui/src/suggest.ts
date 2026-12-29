// Suggestions while a task is typed. They come from the user's own earlier tasks by comparing
// letters. AI is not involved.
import type { Task } from "./backend";

export function suggest(tasks: Task[], typed: string, most = 5): string[] {
  const text = typed.trim().toLocaleLowerCase();
  if (!text) return [];
  const rank = (title: string) => {
    const lower = title.toLocaleLowerCase();
    if (lower === text) return 3;
    if (lower.startsWith(text)) return 0;
    if (lower.split(/[^\p{L}\p{N}]+/u).some((word) => word.startsWith(text))) return 1;
    return lower.includes(text) ? 2 : 3;
  };
  return tasks
    .filter(({ active, done }) => done || !active)
    .map((task) => ({ task, rank: rank(task.title) }))
    .filter((entry) => entry.rank < 3)
    .sort((a, b) => a.rank - b.rank || b.task.createdAt - a.task.createdAt)
    .slice(0, most)
    .map(({ task }) => task.title);
}

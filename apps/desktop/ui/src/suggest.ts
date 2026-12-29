// Suggestions while a task is typed. They come from the user's own earlier tasks by comparing
// letters. AI is not involved.
import type { Task } from "./backend";

const words = (text: string) => text.toLocaleLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/** Whether `typed` is the beginning of `word` with at most `most` letters wrong, missing, added or swapped. */
export function almostBegins(word: string, typed: string, most: number): boolean {
  let before: number[] = [];
  let row = Array.from({ length: word.length + 1 }, (_, index) => index);
  for (let i = 1; i <= typed.length; i += 1) {
    const next = [i];
    for (let j = 1; j <= word.length; j += 1) {
      const same = typed[i - 1] === word[j - 1];
      let cost = Math.min(row[j]! + 1, next[j - 1]! + 1, row[j - 1]! + (same ? 0 : 1));
      if (i > 1 && j > 1 && typed[i - 1] === word[j - 2] && typed[i - 2] === word[j - 1]) cost = Math.min(cost, before[j - 2]! + 1);
      next.push(cost);
    }
    [before, row] = [row, next];
  }
  return Math.min(...row) <= most;
}

const mistakes = (length: number) => (length < 4 ? 0 : length < 8 ? 1 : 2);

/** 0 is the best match. `null` means none. */
function rank(task: Task, text: string, typed: string[]): number | null {
  const title = task.title.toLocaleLowerCase();
  if (title === text) return null;
  if (title.startsWith(text)) return 0;
  const inTitle = words(title);
  const everyWord = (known: string[]) => typed.length > 0 && typed.every((part) => known.some((word) => word.startsWith(part)));
  if (everyWord(inTitle)) return 1;
  if (title.includes(text)) return 2;
  const all = [...inTitle, ...words(task.summary)];
  if (everyWord(all)) return 3;
  return typed.length > 0 && typed.every((part) => all.some((word) => almostBegins(word, part, mistakes(part.length)))) ? 4 : null;
}

const DAY = 24 * 60 * 60 * 1000;

/** Often used and recently used tasks first. A task loses half of its weight in 30 days. */
const weight = (task: Task, now: number) => (1 + Math.log2(1 + task.sessions)) * 0.5 ** (Math.max(0, now - (task.lastUsed ?? task.createdAt)) / (30 * DAY));

export function suggest(tasks: Task[], typed: string, now = Date.now(), most = 5): string[] {
  const text = typed.trim().toLocaleLowerCase();
  if (!text) return [];
  const parts = words(text);
  return tasks
    .filter(({ active, done }) => done || !active)
    .flatMap((task) => {
      const found = rank(task, text, parts);
      return found === null ? [] : [{ task, rank: found, weight: weight(task, now) }];
    })
    .sort((a, b) => a.rank - b.rank || b.weight - a.weight)
    .slice(0, most)
    .map(({ task }) => task.title);
}

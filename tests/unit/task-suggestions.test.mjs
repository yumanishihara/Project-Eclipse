import assert from "node:assert/strict";
import { performance } from "node:perf_hooks";
import test from "node:test";
import { almostBegins, suggest } from "../../apps/desktop/ui/src/suggest.ts";

const DAY = 24 * 60 * 60 * 1000;
const NOW = 1000 * DAY;
const task = (title, values = {}) => ({ id: title, title, active: false, done: true, summary: "", sessions: 1, lastUsed: NOW, createdAt: 0, exceptions: [], ...values });
const find = (tasks, typed) => suggest(tasks, typed, NOW);

test("earlier tasks are found by their beginning, by words in any order, by parts and despite typing errors", () => {
  const tasks = [task("Study calculus chapter 4"), task("Write the history essay"), task("Lab report", { summary: "Photosynthesis experiment" }), task("Übung Analysis")];
  assert.deepEqual(find(tasks, "stu"), ["Study calculus chapter 4"]);
  assert.deepEqual(find(tasks, "essay hist"), ["Write the history essay"]);
  assert.deepEqual(find(tasks, "culus"), ["Study calculus chapter 4"]);
  assert.deepEqual(find(tasks, "calcluus"), ["Study calculus chapter 4"]);
  assert.deepEqual(find(tasks, "histroy"), ["Write the history essay"]);
  assert.deepEqual(find(tasks, "photo"), ["Lab report"]);
  assert.deepEqual(find(tasks, "übu"), ["Übung Analysis"]);
  for (const typed of ["", "  ", "...", "xyz", "chess", "lob"]) assert.deepEqual(find(tasks, typed), [], typed);
});

test("better matches come first, then tasks that are used often and lately", () => {
  const tasks = [
    task("Essay about physics", { sessions: 1, lastUsed: NOW - 200 * DAY }), task("Essay about history", { sessions: 6, lastUsed: NOW - DAY }),
    task("Essay about art", { sessions: 1, lastUsed: NOW - DAY }), task("Read an essay", { sessions: 50 })
  ];
  assert.deepEqual(find(tasks, "essay"), ["Essay about history", "Essay about art", "Essay about physics", "Read an essay"]);
});

test("current tasks and exactly what is typed are not suggested, and the list stays short", () => {
  assert.deepEqual(find([task("Biology", { active: true, done: false }), task("Biology notes")], "bio"), ["Biology notes"]);
  assert.deepEqual(find([task("Biology")], "BIOLOGY "), []);
  assert.equal(find(Array.from({ length: 20 }, (_, index) => task(`Biology ${index}`)), "bio").length, 5);
});

test("typing errors are limited", () => {
  assert.ok(almostBegins("calculus", "calclus", 1));
  assert.ok(!almostBegins("calculus", "clacluus", 1));
  assert.ok(!almostBegins("history", "biology", 2));
});

test("a full history is searched without a noticeable delay", () => {
  const tasks = Array.from({ length: 200 }, (_, index) => task(`Some long synthetic task about topic number ${index} and its many details`, { summary: "words ".repeat(50) }));
  const start = performance.now();
  for (let round = 0; round < 10; round += 1) find(tasks, "detials abuot synthteic");
  assert.ok((performance.now() - start) / 10 < 50, `${(performance.now() - start) / 10} ms`);
});

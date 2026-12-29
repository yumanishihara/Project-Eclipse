# Desktop Acceptance

Checks that need a real computer. **None of them has been executed.** Automated coverage is in the [validation record](phase-ii-validation.md).

Use a separate Chrome profile and invented tasks, pages and explanations only. For each check, note the date, commit, Windows and Chrome version, settings, what you expected, what happened, and pass, fail, blocked or not run. Requirement and defect IDs refer to the [register](../../docs/requirements.md). A corrected defect that appears again is a failure.

To record memory, use Task Manager → Details with the columns **Peak working set**, **Working set** and **Dedicated GPU memory** for `llama-server.exe`, `eclipse-desktop.exe` and `msedgewebview2.exe`. Eclipse shows its own values under **Settings → AI**, and `ai.log` in the data folder records them. Write down which value comes from where. Estimates are not measurements.

## Windows 11

### 1. Installation

- [ ] The installer runs without administrator rights. The SmartScreen warning is as described in the [guide](../../docs/desktop-guide.md).
- [ ] The first start asks for permission to read pages. Both answers work.
- [ ] After loading the extension folder, Eclipse shows **Chrome connected** within 30 seconds.
- [ ] Installing again over a running Eclipse with Chrome open reports no locked file, keeps the settings and reconnects within a minute.
- [ ] **Repair connection** works after `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.project_eclipse.host` was deleted.

### 2. Window, Tray and Background

- [ ] Closing the main window keeps the tray icon, and the `msedgewebview2.exe` processes of Eclipse end. Note the memory with and without a window.
- [ ] With no window open, a page is still checked, a schedule still starts, and a limit still counts.
- [ ] Clicking the tray icon opens the window again. Starting Eclipse a second time does too.
- [ ] **Quit Eclipse** ends `eclipse-desktop.exe` and `llama-server.exe` and releases rules and overlays. Popup blocking stays as it was.
- [ ] Ending `eclipse-desktop.exe` in Task Manager also ends `llama-server.exe`.
- [ ] Autostart starts Eclipse in the tray after signing in, without a window.
- [ ] Shutting down and signing out are not delayed. After the next start, a session that has not ended continues.
- [ ] Both windows are usable at 100% and 200% scaling, in light and dark mode, with the keyboard and with Narrator.

### 3. Browser

- [ ] A site on the blocklist is redirected during a session, and opens again after the session when the address is entered again.
- [ ] A page that does not fit is covered, one that fits is not. Switch tabs during a check: only the page in use is checked, and it is checked again on return.
- [ ] Switch to another program during a check and back.
- [ ] On an invented page that changes its address, title or text without loading, the new content is checked.
- [ ] Private sites and a page with a password field are not read. The popup says why.
- [ ] Without **Allow in Incognito**, Eclipse and the popup say that Incognito windows are not covered.
- [ ] Turn on **Allow in Incognito** for Project Eclipse at `chrome://extensions` and open a new Incognito window. The status in Eclipse changes within seconds.
- [ ] During a session, a suitable and an unsuitable page get the same decisions as in a regular window. The first check shows a note about it.
- [ ] Block an Incognito page, then use another window and return: the cover turns neutral, and the page is checked again.
- [ ] Explain a blocked Incognito page. It opens. Reload it: it is checked again. The page is not in the lists of Eclipse, and its address is in no file of `%LOCALAPPDATA%\ProjectEclipse`.
- [ ] A site on the blocklist shows Chrome's message `ERR_BLOCKED_BY_CLIENT`.
- [ ] Use up a daily limit partly in a regular and partly in an Incognito window. Both count together.
- [ ] Turn the permission off again while an Incognito page is blocked. The cover disappears and the status says "not covered".
- [ ] Popup blocking and **Also block outside sessions** work independently of each other, and neither starts AI.
- [ ] End `eclipse-desktop.exe` during a session: AI overlays go away, blocklist rules stay and are released at the end of the session or after 30 minutes, plus about a minute for the alarm. Note the real time.
- [ ] The same with Chrome closed in between, and with the computer asleep.
- [ ] After an update from a version with the **Website blocking** switch turned on, the popup still shows it. **Move to Eclipse** adds the five websites to the blocklist, they stay blocked, and the switch disappears.

### 4. Sessions

- [ ] Without a task, **Start** asks for one. A meaningless task is not accepted silently, and **Keep it as it is** works.
- [ ] Without a model, the session starts and the task is shown as not checked.
- [ ] A schedule without a task opens the window. Ordinary pages and, with permission, programs wait. Task Manager, settings, the start menu, sign-out, Narrator and Magnifier stay usable. **Skip this session** ends the wait.
- [ ] A schedule ends at the right time. Test sleep across the start and the end, a restart of Windows during a session, and a changed clock and time zone.
- [ ] After a session, open ten pages and programs: `llama-server.exe` does not start, and the number of saved decisions stays 0.

### 5. Applications

- [ ] Both permissions are off at first. Nothing is minimized without them.
- [ ] With the first permission, a program on the blocked list is minimized during a session. It is not closed, and unsaved text is still there.
- [ ] Restore the program ten times: there is no flicker, and the window of Eclipse explains it at most once a minute.
- [ ] With titles, a program is judged by its title. Without them, the title appears nowhere.
- [ ] Test a Store application, a program in full screen, a program with administrator rights (it stays, without an error), two screens and virtual desktops.
- [ ] Password managers and mail programs are not judged.
- [ ] Test with the screen readers and other tools you rely on. Report programs that should be protected.
- [ ] An explanation allows a program until the time shown.

### 6. Limits

- [ ] Set 2 minutes for a website and for a program. Time counts only while they are in front, once, also with two browser windows.
- [ ] Afterwards the open page is covered, a new visit is redirected and the program is minimized, with and without a session. `llama-server.exe` does not run.
- [ ] More minutes, switching the limit off and removing it work at once.
- [ ] The count starts again after midnight. It continues after a restart on the same day.
- [ ] With Chrome closed, or without permission for applications, the limit says that it is not tracked.

### 7. Model and Memory

- [ ] Qwen3.5-4B `Q4_K_M` loads. Note the device shown, the loading time and the memory.
- [ ] Measure, separately for **CPU only** and **GPU only**: free RAM and GPU memory before; the peak while loading; during ten checks; one minute later; one minute after the session; without a window.
- [ ] **GPU only**: compare the device shown with Task Manager. RAM should stay far below the size of the model. With a model that is too large, it fails with an explanation and never runs on the CPU alone.
- [ ] With an integrated and a dedicated GPU, or two dedicated ones: the right one is used, and its free memory is shown.
- [ ] **Automatic** says why if it uses the CPU.
- [ ] End `llama-server.exe` in Task Manager: the page stays open and AI recovers.
- [ ] Start and stop five sessions quickly, also while the model loads: there is never more than one `llama-server.exe`, and none at the end.
- [ ] With a program that uses much memory, AI pauses, says so and resumes. Do not use up all memory.
- [ ] A text file renamed to `.gguf` is refused with a clear message.
- [ ] Ten pages that fit a task and ten that do not: note each label and the time.
- [ ] A sensible explanation is accepted and a meaningless one rejected.

For the accuracy of the whole pipeline, run this in `apps/desktop`. It uses the prompt, options and decisions of the application with the cases in `evaluations/`. Use `--backend cpu` for the second run, and `--limit 20` to try it first:

```powershell
cargo run --release --locked -p eclipse-core --example pipeline -- --runtime "<folder>\llama-server.exe" --model "<file>.gguf" --backend gpu --output result.json ../../evaluations/test_cases.json
```

### 8. Removal

- [ ] A removed task, limit and list entry is no longer in any file of `%LOCALAPPDATA%\ProjectEclipse`.
- [ ] Uninstalling removes the program folder, the autostart entry and the registration of the messaging host. Data is deleted only if chosen.

## Apple Silicon

There is no macOS application yet, and **no compatibility is claimed**, neither for Apple Silicon in general nor for the MacBook Neo (A18 family, 8 GB of unified memory), the intended minimum. CI shows only that the core compiles and that its tests pass on a Mac of GitHub.

These checks can be made on such a computer before Phase III:

- [ ] Note model, chip, memory and macOS version.
- [ ] `cargo test --locked -p eclipse-core -p eclipse-native-host --features eclipse-core/mock-provider` in `apps/desktop`.
- [ ] The same with `ECLIPSE_TEST_LLAMA_SERVER` and `ECLIPSE_TEST_MODEL`, using a `llama-server` with Metal of the release named in `runtime.json`.
- [ ] Run `llama-server` with the recommended model and a context of 2048, once with `--gpu-layers all` and once with `0`. In Activity Monitor, note the memory, compressed memory, swap and memory pressure while loading, working and idle. Memory is shared, so there is one number, not two.
- [ ] Repeat with Chrome and ten tabs open. Note the time for one check and whether macOS starts to swap.
- [ ] End the test program with a signal and check that `llama-server` ends too.

After Phase III, repeat the sections above with menu bar, Accessibility permission, hiding of applications, sleep, and installation.

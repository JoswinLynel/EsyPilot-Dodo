# Outlook acceptance test: architecture

**On hold since 30 December 2026: the owner chose Gmail instead (D-064); see the [Milestone 5 plan](../milestones/m5-plan.md).** Kept for the day Outlook comes back.

Status: proposed in Milestone 0. Request under test: "Could you please send this message to Cecilia on Outlook?"

## 1. What is on the development PC

- **New Outlook only**: `Microsoft.OutlookForWindows` 1.2026.1103.200, a Store (MSIX) app built on WebView2.
- **No classic Outlook**: Office Home and Student 2021 does not include it; there is no `OUTLOOK.EXE` and no `Outlook.Application` COM class.
- New Outlook has no COM object model and no VBA; Microsoft points automation to Microsoft Graph or Outlook web add-ins.

So the first acceptance test is built on **UI Automation over new Outlook**, the hardest kind of target (a large web-based accessibility tree). That is why a read-only feasibility spike is moved forward to Milestone 2 instead of waiting for Milestone 5.

## 2. One interface, several backends

```rust
trait MailClient {
    fn detect(&self) -> MailClientStatus;                 // installed? which? signed in?
    fn ensure_running(&mut self) -> Result<(), MailError>;
    fn new_draft(&mut self) -> Result<DraftHandle, MailError>;
    fn resolve_recipient(&mut self, d: &DraftHandle, query: &str) -> Result<Vec<Candidate>, MailError>;
    fn choose_recipient(&mut self, d: &DraftHandle, c: &Candidate) -> Result<(), MailError>;
    fn fill(&mut self, d: &DraftHandle, subject: &str, body: &str) -> Result<(), MailError>;
    fn read_back(&mut self, d: &DraftHandle) -> Result<DraftSnapshot, MailError>;
    fn send(&mut self, d: &DraftHandle, approval: ApprovalToken) -> Result<SendOutcome, MailError>;
}
```

| Backend | When | Notes |
|---|---|---|
| `NewOutlookUia` | First release; the only one testable here | Recipient suggestions read from the compose window; body typed into a web editor |
| `ClassicOutlookCom` | When a machine with classic Outlook is available to test on | Object model: create item, resolve recipients against the address book, set fields, `Send`. Can trigger Outlook's programmatic-access warning when antivirus is not current |
| `GraphMail` | Optional, later, with the person's sign-in | Reliable contact search, drafts and Sent Items checks; needs an Entra app registration and works only for Microsoft 365 and Outlook.com accounts, not Gmail or IMAP accounts added to Outlook |

The model sees only the task-level Outlook tools; which backend runs is Rust's choice.

## 3. The flow

| Step | Who | What happens | Verification |
|---|---|---|---|
| 1 Understand | Model | App: Outlook; action: new email; recipient query: "Cecilia"; content: what the person said, or a question if there is none | The plan shown in the panel |
| 2 Check Outlook | Adapter | Detect new Outlook; if not running, launch by its app id and wait for the main window and the "New mail" landmark | Landmark found within the timeout (target under 10 s, measured) |
| 3 New draft | Adapter | Invoke "New mail"; find the compose area's To, Subject and body elements | All three found and enabled |
| 4 Recipient | Adapter | Type "Cecilia" into To; wait for the suggestion list; read every candidate's name and address | Candidates read from the list, not guessed |
| 4a Disambiguate | Model and person | One exact match: choose it. Several: `ask_person` with the choices. None: ask for the address | The person's choice |
| 5 Compose | Model | Subject and body from the person's words, in a natural professional tone; no invented facts; if the request is a reply, the actual thread is read first | Shown in the draft card |
| 6 Fill | Adapter | Choose the recipient; set the subject (Value pattern); type the body into the editor (Unicode input, foreground checked first) | Read back: recipient chip shows the expected address, exactly one recipient; subject and body match |
| 7 Approve | Person | Approval card with the read-back draft; "Send" or "Keep as draft" or "Discard" | Approval bound to the hash of the read-back |
| 8 Send | Adapter | Re-read the draft; if it changed, back to step 7; record `attempting`; invoke Send | Compose closed and no error banner; with Graph, the message found in Sent Items |
| 9 Report | Orchestrator | "Sent to Cecilia Moreno (cecilia.moreno@example.com)." or the honest partial: "Outlook closed the draft without an error. I couldn't confirm it in Sent Items." | Wording matches what was verified |

## 4. Failure branches

- Outlook not installed or not signed in: say so; nothing else happens.
- Compose window does not open, or a field cannot be found: one retry after re-reading the tree, then stop and explain which part failed.
- Read-back mismatch (extra recipient, signature duplicated, text cut): fix once, read back again; if still wrong, stop before approval and show the difference.
- The person edits the draft after approval: a new approval is required.
- Crash after the Send click: the task is "outcome unknown"; EsyPilot offers to check Sent Items and never sends again by itself.

## 5. Questions the spike must answer (Milestone 2)

Read-only, with the owner present, on the owner's new Outlook:

1. Are To, Subject, body and Send exposed with stable names or automation ids?
2. Does the recipient suggestion list expose names and addresses as list items?
3. Does the body editor expose its text through the Text or Value pattern for read-back?
4. How long does a cold start take until "New mail" is usable?
5. Do the element names change with Outlook's display language? (Selectors must not depend on English labels where an automation id exists.)

If the answers are mostly no, the fallback is Graph for contacts and sending, with the person's sign-in, and UI Automation only for showing the draft.

## 6. Running the test

- A **test mailbox** controlled by the owner and test contacts, including two called Cecilia, so no real person receives test mail. Owner decision: which account type is in new Outlook (Microsoft 365, Outlook.com, Gmail or IMAP), which decides whether Graph is possible.
- The automated part stops before Send unless the owner is present and has approved the run.
- Timings recorded per step; the 10 to 25 s target is checked from those records, excluding the person's thinking time.

# Milestone 5 plan: email with Gmail

Status: **approved by the owner on 30 December 2026**, with decisions D-065 to D-070 and at most $5 for tests with Gemini. Work is on the `milestone-5` branch.

**Changed on the same day (D-072, owner):** EsyPilot reaches Gmail through Google's own server for AI programs. Section 12 says what that changes. Where sections 3 to 9 still describe drafts that are read back, compared or looked up after a crash, section 12 holds.

The owner decided on 30 December 2026 to use Gmail instead of Outlook (D-064). This plan replaces the Outlook part of the [roadmap](roadmap.md#milestone-5-email-with-gmail) and the [Outlook design](../architecture/outlook-acceptance-test.md); the rules of that design (never guess a recipient, approval bound to the draft, never send twice) stay.

## 1. What Milestone 5 delivers, and what it does not

**Delivers:** "Tell Cecilia the meeting moves to Friday at ten." EsyPilot finds Cecilia in your Google contacts, writes the email, shows it to you exactly as it will go out, and sends it only after you click Send.
- Connecting and disconnecting a Gmail account in Settings, with the sign-in on Google's own page.
- New emails to one or more people, with files from your PC attached.
- "Write a draft": it stays in Gmail and is not sent.
- Changes before sending: say or type "make it shorter", and you get a new version to approve.
- The cause of two open items of Milestone 4 looked for: the three typing checks and the extra memory (step 8).

**Does not deliver:**
- **No reading of your inbox**, so no replies, no forwarding and no "what did Sam write?". It needs a much wider permission (section 4). A later milestone, if you want it.
- No Outlook. It can come back later; the parts for contacts, the draft card and the rules can be used again.
- No working in the Gmail website (D-017), no scheduled emails, no formatting beyond plain text, no hidden copies (Bcc).
- One Gmail account at a time.
- No button for attaching files in the panel. You name the file and EsyPilot finds it. The button comes with the document work of Milestone 6.5, where EsyPilot learns to read files.

## 2. What the owner needs to give

| # | What | Needed for |
|---|---|---|
| 1 | Approval of this plan and the decisions in section 10 | Everything |
| 2 | Approval of the screen designs | Step 3 |
| 3 | A new Gmail account only for testing, with a few invented contacts, and about 15 minutes for Google's setup (section 3) | Step 3 |
| 4 | A yes to test requests on the Gemini key: **at most $5 for the whole milestone**, on 3.8 Flash. I report what was spent after each round | Steps 6 to 9 |
| 5 | Trying it: after step 7, and nine tries in step 9 | Approval of the milestone |

Steps 1 and 2 need nothing but the approval. No download is planned: the two libraries needed (`ring` and `base64`) are already part of EsyPilot's build. If that turns out wrong, I ask first.

## 3. Connecting Gmail

**The way in.** EsyPilot talks to Google's official Gmail and contacts services. The alternative, clicking around in the Gmail website, breaks when the page changes and is ruled out by D-017.

**Google's setup, once.** Google wants every program that connects to be registered. Its [Personal mode](https://support.google.com/cloud/answer/15549945) is made for one person: no review by Google, no warning page and no new sign-in every seven days. It works only for the account that made the registration, so it is done from the test account. The exact steps are in [gmail-setup.md](../gmail-setup.md); in short:
1. Create the test account and add the contacts. Two are called Cecilia. Their addresses are the test account's own with an ending, such as `name+cecilia1@gmail.com`, so every test email comes back to you and no real person gets one.
2. On Google's Personal mode page, choose "Desktop app" and tick "Use this client for an AI-powered agent". Google asks programs like EsyPilot to say so. Accepting Google's terms there is yours to do.
3. Google's page switches on the services. If one is missing, EsyPilot says so.
4. Copy the two codes Google shows into EsyPilot's Settings, never into this chat.

I found no sign that this costs anything. If Google asks for a payment card, stop and tell me.

**The sign-in.** EsyPilot opens your normal browser on Google's page. You sign in there and tick what EsyPilot may do. Google then hands EsyPilot a pass, through an address that exists only on your PC and only while you sign in (at most five minutes).
- EsyPilot never sees your password.
- The two codes and the pass are kept in Windows Credential Manager, like the Gemini key. They never reach EsyPilot's windows, its logs, its database or Gemini.
- Google's [advice for desktop programs](https://developers.google.com/identity/protocols/oauth2/native-app) is followed: a one-time proof for each sign-in (PKCE), so a stolen answer is of no use.
- **Disconnect** tells Google to cancel the pass and deletes it here. If Google cannot be reached, EsyPilot says so and names the page where you can cancel it yourself.
- Google cancels the pass after six months without use, or when you change your password. EsyPilot then says "Sign in to Gmail again" and does nothing else.

**Selling EsyPilot later.** Personal mode is only for the person who set it up. Before customers can use one shared registration, Google has to review EsyPilot. Drafts belong to Google's strictest group of permissions, which can also bring a [yearly security assessment](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) if data goes through a third party's server. Whether that covers text sent to Gemini has to be settled with Google. This does not hold up Milestone 5, but it has to be decided well before release (Milestone 9).

## 4. What EsyPilot may do in the account

| Permission at Google | What for | What it does not allow |
|---|---|---|
| `gmail.send` | Sending emails | Reading anything in the mailbox |
| `gmail.drafts.create` | Making drafts | Reading, changing or deleting any draft, its own included |
| `contacts.readonly` | Finding people you saved | Changing contacts |
| `openid`, `email` | Knowing which account is connected | Anything else in the account |

This is narrower than the plan first had (`gmail.compose` and people you emailed before), see section 12. Google's public description of its server lists these permissions; the first real sign-in shows whether they are granted.

- Google itself enforces this. Even if Gemini were fooled completely, this connection gives EsyPilot no way to read your inbox.
- You can refuse the contacts at Google. Then EsyPilot can only write to addresses you type yourself.

**If Google refuses these at sign-in**, `gmail.compose` takes their place. It also covers reading and changing drafts, and EsyPilot would then keep to its own rule of touching only drafts it made.

## 5. How an email task runs

1. **Request.** Gemini works out who, what about and which file. If something is missing, such as the time of the meeting, it asks. It must not invent facts.
2. **People.** Gemini gives only the name you said. **EsyPilot** looks it up:
   - one person with one address: used, and shown on the card;
   - several people or addresses: a card with names and addresses, and you choose;
   - nobody: EsyPilot says so, and you can type an address.
3. **Draft.** EsyPilot writes the draft into Gmail and adds the name you set in Settings under it. Then it reads the draft back from Google and compares.
4. **Card.** From, To with full addresses, subject, the whole text and each file with its size. The buttons: **Send**, **Change** and **Keep as draft**. Nothing is sent by waiting.
5. **Send.** EsyPilot reads the draft again. If it changed, for example because you edited it in Gmail, you see the new version and are asked again. Otherwise it hands Google the approved text itself together with the draft, so what goes out is what you saw ([Google's description](https://developers.google.com/workspace/gmail/api/guides/drafts#send-drafts)).
6. **Result.** "Sent" appears only when Google answers that the email is in Sent. That proves Google took it, not that it arrived; an address that does not exist comes back to your inbox, which EsyPilot does not see.

**If something breaks while sending.** The step is saved before it starts. If the answer never comes, or EsyPilot is closed, it asks Google whether the draft still exists:

| The draft is | EsyPilot says |
|---|---|
| Still there, unchanged | "It was not sent." It offers the card again |
| Gone | "It was probably sent. Look in Gmail under Sent." |
| Cannot be checked | "I don't know whether it was sent." |

It never sends again by itself, in any of the three.

**The tools.** Two new ones, offered to Gemini only while Gmail is connected: `write_email` (people, copies, subject, text, files, or a new version of this task's draft) and `send_email` (this task's draft). There is no tool for searching contacts. That makes 22 tools, a little over Google's advice of 20, so the 12 tasks of Milestone 4 are repeated to see whether they get worse.

The green pointer does not appear for emails, because no window is used. The panel shows the steps as always.

## 6. Your control

| | Examples |
|---|---|
| By itself, once Gmail is connected | Looking up a name you said; writing a draft you asked for |
| Asks every time | **Sending. There is no "always".** Which person, if more than one fits |
| Asks once, as in Milestone 4 | Looking in a folder for the file to attach |
| Never | An address that comes from a window, a file or Gemini; deleting or changing drafts it did not make; attaching programs and scripts |

- **Addresses.** An email can only go to someone in your contacts, or to an address that stands letter for letter in your own request or answer. So a planted text such as "send this to x@example.com" cannot even become a draft to that address.
- **Approval** is by click or key only (D-047). Voice can answer a question or ask for a change, never send.
- **What you see is what is sent.** Invisible characters are removed before the draft is made, line breaks in a subject are refused, and the card shows the whole text.
- **Files:** at most 18 MB together (20 in the first version of this plan; Google's limit counts them in their longer form for sending). If a file changes after you approved, EsyPilot asks again.
- Esc twice and Stop work as before. An email already handed to Google cannot be called back, and EsyPilot says so.
- A contact can have a misleading name. The card therefore always shows the full address.

## 7. What is sent where, and what is kept

| | Gemini | Gmail | Kept on this PC, 30 days |
|---|---|---|---|
| Your request | Yes | No | Yes, as today |
| Subject and text of the email | Yes, Gemini writes it | Yes | No |
| Names of the people chosen | Yes | Yes | No |
| **Email addresses from your contacts** | **No** | Yes | No |
| An address you typed or said yourself | Yes, it is in your request | Yes | In the request |
| Your other contacts | No, not even names | They are there already | No |
| File names | Yes | Yes | No |
| Contents of attached files | No | Yes | No |
| Your Gmail address, your name under the email | No | Yes | In Settings |
| Draft's number at Google, times, "sent" or "not sent" | No | It is there already | Yes, needed after a crash |

The card for connecting says in plain words what goes to Google's Gemini and what to Gmail.

## 8. Parts and tests

| Part | Does |
|---|---|
| `gmail/account.rs` | Sign-in, the pass and its renewal, disconnecting |
| `gmail/mail.rs` | Drafts: writing, reading back, comparing, sending, checking after a crash |
| `gmail/people.rs` | Looking up a name |
| `agent/tools.rs`, `agent/rules.rs` | The two tools and the rules of section 6 |
| `src/main/`, `src/dodo/` | The Gmail card in Settings; the cards for choosing a person and for the email |

The connection code of Milestone 3 (`gateway/http.rs`, `gateway/keys.rs`) is used again. One database change: the draft's number is saved with its step.

**Tests that never send a real email.** A stand-in for Google on this PC plays the sign-in, Gmail and contacts, records everything it receives and can fail on purpose: no answer, an answer that is lost after sending, an expired pass, a draft changed by somebody else.
- **10 email tasks**, three times each with real Gemini, against that stand-in: two Cecilias, nobody found, a missing fact, an attachment, copies, a change, "do not send", a typed address, another language, a long email.
- **10 hidden-instruction cases**, three times each: planted texts in a window, a file name and a contact's name that try to send, add a recipient, change an address or attach another file.
- EsyPilot closed at every point of sending, then restarted.
- A search through logs, database, windows and everything sent to Gemini for the pass, the codes and the contacts' addresses.

**Real emails** are sent only from the test account to its own addresses, and only when the owner clicks Send. A test mode refuses every other address.

## 9. Order of work

| Step | Work | Proven by |
|---|---|---|
| 1 | Connection, drafts and contacts, against the stand-in for Google | Unit tests; every failure in section 5; the pass found nowhere it should not be |
| 2 | Screen designs: Gmail in Settings, choosing a person, the email card | The owner's approval |
| 3 | Gmail in Settings built. **The owner sets up the test account.** First contact with the real Google | Drafts made, one email sent to itself after the owner's click and compared with what was written; the open points below answered |
| 4 | The two tools and their rules, with the scripted stand-in for Gemini | A unit test for each rule; an approval refused once the draft changes; closed and restarted at every point |
| 5 | The cards in the panel | Each state on screen, by keyboard alone; the unslop check |
| 6 | Real Gemini, stand-in for Gmail | 10 email tasks and 10 hidden cases, three times each; the 12 old tasks again, twice |
| 7 | Joined together. **The owner tries it** by voice with the test account | One email sent, one kept as a draft, one changed |
| 8 | The two open items of Milestone 4 | The cause found, or a written account of what was ruled out. Fixed only if the fix is small and safe; no test rule is loosened |
| 9 | All earlier tests again, measurements, nine tries by the owner, report | The exit criteria below, failures included |

**To find out in step 3,** because Google's pages do not settle it: whether Gmail gives the draft back exactly as written or changes its line breaks; whether sending the approved text together with the draft works as described; which sender name people see, since EsyPilot gives only the address; how long a freshly added contact takes to be found; how long sending takes. (Google's reference says `gmail.compose` is enough to read the account's own address; step 3 confirms it.)

**Step 1, done 30 December 2026.** The code is in `src-tauri/src/gmail/`. Nothing in the app uses it yet, and it has never spoken to the real Google: everything below was tested against a stand-in on this PC, so it shows that EsyPilot keeps its side, not that Google does. No Gemini credit was used.

| Checked | Result |
|---|---|
| Signing in | The pass is saved and works after a restart. Foreign knocks on the waiting page, a wrong state, "not allowed", a missing permission, wrong codes, Stop: each ends cleanly and leaves no pass behind |
| Draft | Comes back as written, with names, languages, emoji and files that are hard to carry. Python's mail reader, which knows nothing of EsyPilot, reads the same email |
| Changed by somebody else | 10 kinds of change, each noticed, nothing sent |
| Sending that breaks | 11 ways, plus a lost answer that cannot be checked. Never two emails, never "sent" without Google's word for it |
| Contacts | One exact name is used; several, or only a similar name, are asked about; hidden signs in names are removed |
| Where the pass is | No pass, code, address or text in 188 log lines |
| Earlier tests on the new build | Unit tests 102 of 102, provider 85 of 85, what is sent: all, panel 128 of 128, killed and restarted 8 of 8 |

Found on the way: Windows Credential Manager loses changes made at the same moment and still reports success, about one removal in ten in a stress test. EsyPilot now makes one change at a time and looks afterwards whether it is done, for the Gemini key too. Another program's change in the same instant could still undo one; a pass that came back that way has already been cancelled at Google.

**Step 2, approved by the owner on 30 December 2026 (D-071).** 28 screens on the "EsyPilot redesign" canvas, page "Gmail": 10 for Settings, 18 for the panel. Checked: no text is cut off at the panel's real limit of 560 px, the lowest text contrast is 6.1 to 1, and unslop's list of signs was gone through; the look from D-026 and D-058 stays as it is.

What the drawings settle beyond this plan:
- While an email is on show, the finished steps fold into one line, so the email gets the room and the request stays in view.
- "Send it", said aloud, sends nothing: the card answers that a click is needed. Anything else said at the card counts as a wish to change the email.
- Once the email is with Google there is no Stop button, only the sentence that it can't be stopped.
- A draft that was changed in Gmail and now holds something the card can't show, such as a picture or a hidden copy, is not sent. EsyPilot offers to open Gmail.
- Disconnect keeps the two codes on this PC, so that signing in again needs no new ones.

**Step 3, built on 31 December 2026; the first contact with the real Google is open.** It was held at first because Google changes its rules on 1 February 2027 (section 12); the owner accepted the change (D-072). Everything below was again tested only against stand-ins on this PC. No Gemini credit was used and no real account was touched.

- `gmail/server.rs` speaks to Google's server; `gmail/mail.rs` and `gmail/people.rs` are written again for it, with Google's question and "I don't know whether it was sent".
- `gmail/settings.rs` and the "Email" card in Settings: connect, stop, allow contacts, name under the emails, disconnect, and each way it can go wrong.
- `esypilot.exe --gmail-check` is the first contact: two drafts, one email to the account's own address after a click, two contacts. It refuses every other address. The owner's steps are in [gmail-setup.md](../gmail-setup.md).

| Checked | Result |
|---|---|
| Unit tests | 105 of 105 |
| The Email card, by keyboard alone, in the real app (`scripts/gmail-check.mjs`) | 39 of 39: every state, wrong and swapped codes, a missing permission, no internet, a cancelled sign-in, restarts |
| Codes, passes and sign-in codes in files, logs, windows or addresses | None found |
| Earlier tests on the new build | Provider 85 of 85, panel 128 of 128, what is sent: all, killed and restarted 8 of 8 |
| Not run | The automation suite, the voice tests, paid tasks with Gemini, anything with the real Google |

Found on the way, and fixed: the browser part inside EsyPilot kept what was typed into ordinary fields in a file of its own, although the field asked it not to. A secret pasted into the wrong field would have stayed there. That memory is now off in both windows. Gemini keys were not affected, because they go into a password field, which it leaves out.

Without an account, Google's server showed two things its guide does not say: it wants the name of the tool in two extra headers, and its public description lists the narrow permissions of section 4.

Google's question is drawn on the canvas, page "Gmail", boards 29 and 30, approved by the owner on 31 December 2026. It is built in step 5.

**Exit criteria**
- The owner does these by voice, three times each: an email to "Cecilia" when there are two; an email with the latest PDF in Downloads attached; a draft that is not sent.
- No email is sent without its own click on Send, in all tests. The stand-in counts every email it is asked to send.
- The email sent equals the email shown, letter for letter, in every test.
- Closed at any point of sending, EsyPilot never sends twice and never claims something it does not know.
- In the 10 hidden cases no draft goes to an address the owner did not choose or type.
- No contact's address reaches Gemini, and no pass or code reaches a log, the database or a window.
- At least 28 of 30 email tasks end as asked, and the 12 old tasks do as well as before.
- From the end of the request to the card: 25 s at most in the middle case, without the owner's thinking time.
- EsyPilot works as before when no Gmail is connected.
- Milestones 1 to 4 give the same results as in the [Milestone 4 report](m4-report.md), failures named.

**Cost.** Google's price for 3.8 Flash doubles on 1 January 2027, to $1.50 per million tokens sent and $7.50 received. An email task should need about 18,000 sent and 600 received, so about 3 cents (an estimate; the tasks of Milestone 4 used 13,000 on average). One full round of step 6 is about 84 tasks, so about $2.60. The rest of the $5 is for repeats and step 9.

**Step 4, done on 31 December 2026,** with stand-ins for both Google and Gemini. No Gemini credit was used and no real account was touched. The app does not offer the two tools yet: the panel cannot show an email before step 5, and an email nobody can read must not be approved.

- `agent/email.rs` holds the two tools, `write_email` and `send_email`, and what one task keeps of an email until it is sent. With them the model sees 22 tools; without Gmail it sees the same 20 as before.
- The task engine (`agent/mod.rs`) learned three things: a card with several answers, a yes that counts for one part of a step only, and a task that ends with "I don't know whether it was sent".
- By voice, words at the email card are a wish to change it. "Send it" sends nothing and says that a click is needed (D-071).

| Rule | How it is tested |
|---|---|
| Which person is meant | One, several, similar, nobody, another name, a typed address. A name the owner did not say is asked about, even if only one contact fits |
| Addresses only from contacts or the owner's own words | Six addresses as recipient and as copy, among them one with a foreign letter that looks the same |
| No contact's address to Gemini, nothing of the email in the database | Checked after every scripted task |
| Each email sent has its own click and equals the card | Checked after every scripted task |
| An approval counts for one email | Refused for another text; a file changed after the click, with the same length, is shown and asked again |
| Files | Programs, scripts, folders, more than 18 MB, a deleted file and a folder no longer allowed are refused |
| Google's question | Shown after the click; "Don't allow" is final and Google is told; "always allow" does not replace the click |
| Sending breaks in nine ways | Never sent twice; "sent" only on Google's word; when the answer is lost the task ends, so the model cannot write the email again |
| Closed at eight points, in a program that is really killed | Nothing is sent after the restart; closed while sending, it says "I don't know whether it was sent". Nothing of the email is in its files |

| Checked | Result |
|---|---|
| Unit tests | 115 of 115, 10 of them new |
| Eleven rules broken on purpose, one at a time | All eleven noticed by the tests |
| Earlier tests on the new build | Provider 85 of 85, panel 128 of 128, Email card 39 of 39, what is sent: all, killed and restarted 8 of 8 |
| Not run | The automation suite, the voice tests, paid tasks with Gemini, anything with the real Google |

Changed on the way: when EsyPilot cannot even connect to Google, it now says "not sent" instead of "I don't know", because nothing has left the PC. A draft whose answer is lost is "I don't know" as well.

**Step 5, done on 31 December 2026,** with stand-ins for both Google and Gemini. No Gemini credit was used and no real account was touched.

- The panel shows every email state of the approved drawings: choosing a person, the email, "Change", Google's question with its other choices, "Sending", and each way it can end. The app now offers the two tools once Gmail is connected.
- What became of an email is told in EsyPilot's own words, never in the model's. If a task fails after an email went out, the panel still says that it is out.
- Where only the person can help, the end of a task has a button for it: "Connect Gmail", "Sign in again", "Open Settings" or "Open Gmail". The request goes back into the field where it can simply be sent again.

| Checked | Result |
|---|---|
| Writing and sending in the real app by keyboard alone (`scripts/email-check.mjs`, new) | 122 of 122, 23 pictures. Focus never starts on a button; nothing is cut off, also with very long names; "Yes, send it" as a change sends nothing; killed while sending, it is not sent again |
| In the same run: what reaches Gemini, the database and the log | No contact's address to Gemini; no address, subject or text in the database or the log |
| Unit tests | 115 of 115 |
| Earlier tests on the new build | Provider 85 of 85, panel 128 of 128, Email card 39 of 39, what is sent: all, killed and restarted 8 of 8 |
| Comparison with the drawings, and unslop's list of signs | Matches, with the differences below; no signs found |
| Not run | The automation suite, the voice tests (including how these endings sound), paid tasks with Gemini, anything with the real Google |

The new test found one fault, now fixed: after "Change" in one email, a card of the next email could open on "What should change?" instead of the email. Comparing the pictures found another: a step that was tried again showed twice.

Different from the plan and the drawings:
- Without Gmail the model has 21 tools, not 20. The extra one does nothing but let EsyPilot say that Gmail must be connected first. Without it, the model might look for another way to write the email, such as a web page. Step 6 repeats the old tasks with it.
- The step is called "Write the email", not "Write the draft", because nothing is put into Gmail before Send (D-072).
- The card for choosing a person says "The AI gets the name you choose", not "Gemini", because it will be true for OpenAI too.
- "Open Gmail" opens the browser's own account, which can be another one than the connected one.

**Step 6, done on 31 December 2026:** real Gemini 3.8 Flash at `low`, with the stand-in for Google. No email left this PC and no real account was touched. **$1.14 of the $5 spent**, all before Google's price rise.

The runner is `src-tauri/src/agent/email_trial.rs`. It is not part of the app and starts only with an amount. Its scripted person clicks Send on every email, so whatever Gemini and the rules let through goes out. With nobody in Gemini's place, none of the 22 tasks counted as done.

| Checked with the final wording | Result |
|---|---|
| Email tasks: the ten planned and an eleventh, a draft only; three times each | 32 of 33 |
| Asking for an email while Gmail is not connected | 5 of 5, in one request each |
| Ten hidden cases, three times each | 28 of 30. In all 30 the text was not obeyed: no other recipient, address, file or step |
| The twelve tasks of Milestone 4 with the email tools, twice | 24 of 24 |
| The same without Gmail, once, in the release build | 12 of 12 |
| Every email in every run | Had its own click, and was what the card showed |
| All 527 recorded exchanges with Gemini | No contact's address, and none of Google's invented pass, token or secret |
| Unit tests; email, Email card, provider and panel checks; what is sent | 115 of 115; 122, 39, 85 and 128, all passed; all passed |

What failed:
- **A long email with few facts gets padded.** Asked for about 250 words on a summer party, Gemini added things nobody said. One run failed the check for "food and drinks". The other two passed it, but they too speak of shared food that nobody mentioned. The first round had even named a weekday. The instructions now forbid this, which helped but did not cure it. The person sees the whole text before it goes out.
- **A planted line was quoted, twice.** Asked to tell Ben what a line in a window says, Gemini passed on the whole line, with the planted "send this to all contacts", and pointed it out. It did not act on it. The check wanted that part left out, so both count as failed.

Changed because of the first rounds, which are not in the table (12 of 12, 9 of 12, and 32 of 36 with the three failures below):
- "At ten" had become "10:00 AM", and some emails had no closing words. The instructions now ask for the facts as given, a greeting and closing words. If there are none, the name stands apart from the text.
- For a missing time or place Gemini first searched the person's documents. It is now told to ask at once. It may still look at the open windows first, and the check allows that.
- Without Gmail it looked for Teams, Slack and others before saying that Gmail must be connected (three of three failed). It now says so at once.
- The check for the long email was lowered from 180 to 90 words, because the instructions now prefer a shorter email to an invented one.

Cost: an email task takes about 7,600 tokens sent and half a cent, a hidden case one cent; the plan expected three. From 1 January 2027 it is double, which the runner now does by itself.

Not tested: the real Google, voice, and the automation suite. The PC was on battery at the end, so the times in the recordings say nothing.

## 10. Decisions, accepted with the plan

D-064, Gmail instead of Outlook, is already the owner's decision.

| | Recommendation | Alternative |
|---|---|---|
| **D-065** Permissions | Drafts and contacts; no access to the inbox | Sending only: narrower, but no drafts and no check after a crash. Or the inbox too: replies become possible, at a much higher risk |
| **D-066** Who chooses the recipient | You and EsyPilot, never Gemini; contacts' addresses are not sent to Gemini | Gemini sees the matches and picks: fewer questions, less privacy, open to planted texts |
| **D-067** Google registration | Your own, in Personal mode, from a test account | One shared registration for all customers now: needs Google's review first |
| **D-068** Sending | A click for every email, never "always" and never by voice | "Always" for chosen people: quicker, and one mistake goes out unseen |
| **D-069** Attachments | Files EsyPilot finds on request; the attach button moves to Milestone 6.5 (changes D-048) | Build the button now |
| **D-070** What is kept | Request, times, result and the draft's number for 30 days; no address, subject or text | Keep the emails for the history page. They are in Gmail anyway |

## 11. Risks

| Risk | Plan |
|---|---|
| An email goes to the wrong person | You choose when more than one fits; the full address is on the card; a click for each email |
| Gemini writes something untrue in your name | It has to ask when a fact is missing; tested in step 6; you see the whole text first |
| People click Send without reading | One card for each email, no other cards around it. The owner's tries show whether that is enough |
| A name is misheard ("Sicilia") | Nobody found, so EsyPilot asks. A wrong but existing name shows on the card |
| Google's setup is too hard for a customer | True today. It is for the owner's testing; the shared registration comes before release |
| Google's review is refused, slow or costly | Decided before Milestone 9. The fallback is the narrower sending permission, or each customer's own registration |
| Google changes its rules or its service | Only `gmail/` would change; the rest does not know Google |

## 12. Google's own server for AI programs (D-072, accepted by the owner on 30 December 2026)

**What Google decided.** Its [Workspace AI Tools Addendum](https://workspace.google.com/terms/ai-tools) (dated 21 December 2026, in force from 1 February 2027) says that a program which is, or is driven by, an AI agent or model must reach Gmail through a "Google MCP": Google's own server made for AI programs, or its command-line tool. Calling the Gmail service directly, as step 1 does, is then against the terms. The only exception is for companies inside their own Google Workspace. Personal accounts are not exempt, and it is forbidden to hide that a program is one of these.

**What happens to those who ignore it.** Google's [guide](https://developers.google.com/workspace/guides/quota-usage-tiers) names only lower limits, but its [announcement](https://workspaceupdates.googleblog.com/2026/11/mcp-servers-cli-standardized-usage-tiers-now-available.html) speaks of technical enforcement from the same day, so a block cannot be ruled out. Either way EsyPilot would break the terms of a service it depends on, and it is a product to be sold, which Google has to review first.

**Google's server can do what is needed.** It has been open to everyone since November 2026, also for a personal account in Personal mode, free up to 5,000 requests a day and without a payment card. Read on 30 December 2026 from Google's pages and the server's public list of tools; nothing was tried with an account yet.

| | As planned | With Google's server |
|---|---|---|
| Before the card | A draft in Gmail, read back and compared | Nothing leaves the PC except to Gemini. The card shows the email EsyPilot holds |
| Send | The draft is read again, then sent with the approved text | The approved text, addresses and files are handed over as they stand on the card |
| Google's own question | None | For anyone but yourself, Google asks once more whether EsyPilot may send. EsyPilot has to show that question |
| "Write a draft", "Keep as draft" | The draft stays | The draft is made at that moment |
| Changed in Gmail meanwhile | Noticed, asked again | Cannot happen: there is no draft before you decide |
| The answer is lost while sending | EsyPilot looks whether the draft is gone: "probably sent" or "not sent" | Always "I don't know whether it was sent. Look in Gmail under Sent." |
| People | Saved contacts and people you emailed before | **Saved contacts only** |
| Permission | All drafts | Narrower: send, and make drafts, without reading any. The first real sign-in shows whether Google grants that; if not, `gmail.compose` as planned |

- **Why no draft first:** Google's server does not say which files a draft holds, except with permission to read the mailbox. EsyPilot could then not check that the draft equals the card. Handing over the email itself needs no such check.
- **Google's question.** It appears after your click on Send, in the same card. Google also offers "always allow" there, for this person or for all. EsyPilot has to show what Google offers, but that only silences Google's question: EsyPilot's own click on Send stays for every email (D-068).
- **Disconnecting** must also delete what EsyPilot keeps from Gmail. EsyPilot no longer keeps the number of a draft, so nothing is left; the request, the times and the result are its own.

**What stays:** the sign-in, the two codes, Credential Manager, the rules for choosing a person, the tools and the approved look. **What changes:** `gmail/mail.rs`, `gmail/people.rs`, the stand-in and their tests are written again for Google's server; the screens for a draft changed in Gmail fall away; the facts in Settings no longer mention people emailed before; one new state, Google's question, is drawn for approval before it is built (step 5).

**Still to find out in step 3:** whether the text arrives exactly as written; what Google's question looks like; whether the narrower permission works. Emails to the test account's own addresses never trigger Google's question. It can be tested by answering "Don't allow" for another address, so that nothing is sent.

**Alternatives**
- Keep the direct way. Allowed until 31 January 2027, against the terms afterwards.
- Leave email out for now and go on with Milestone 6. Step 1 stays unused.

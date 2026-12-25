Replies written by hand from the providers' documentation, to guide the adapters. They are **not** recordings and do not
count as evidence that an adapter works (Milestone 3 plan, step 4). 

`recorded/gemini-3.8-flash/` holds **real replies** from Gemini, recorded on 25 December 2026 with
`esypilot --record-provider`. The questions were invented. One thing was changed: Google's sealed reasoning
(`signature`) cannot be read, so it cannot be checked before it becomes public, and invented data of the same length
stands in its place. `summary.json` has the times and tokens of each reply.

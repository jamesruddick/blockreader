# Security

## Reporting a Problem

Please report security problems privately. Open the **Security** tab of this repository and choose **Report a vulnerability**. Do not open a public issue.

Include what you did, what happened, and the version shown in Settings. If a transaction or block triggers the problem, its ID is enough. Please do not attach harmful files.

You can expect a first reply within a week.

## What Counts

Everything in the blockchain is treated as hostile. These are security problems:

- Chain content that runs, loads something, or changes the page
- A full image reaching the browser before it is tapped
- A block, script, or file that crashes the program or makes it use far too much memory
- Another website reading from or writing to a running BlockReader
- Any write to the blocks folder

## Known and Accepted

BlockReader has no password and no encryption, so anyone on the same network can use it. It is meant for home networks and must never be reachable from the internet. Only the latest version gets fixes.

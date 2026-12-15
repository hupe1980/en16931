# Security

Security fixes target the latest published release of `en16931`,
`en16931-formats` and `en16931-cli`; older versions may require an upgrade.

Report suspected vulnerabilities privately using **Report a vulnerability** on
[GitHub Security](https://github.com/hupe1980/en16931/security). If that action
is unavailable, do not post vulnerability details publicly; open an issue asking
for a private channel instead.

Include the affected version, a minimal reproducer and the potential impact.
Use synthetic invoices; never include real customer, supplier or bank data.

In scope, among others:

- a validation verdict that a crafted document can flip (a wrong invoice passes,
  a correct one fails);
- a reader or the ZUGFeRD extraction exceeding its documented limits, panicking,
  or looping on hostile input;
- a writer emitting a document that does not say what the model says.

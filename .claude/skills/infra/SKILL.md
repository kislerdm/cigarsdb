---
name: infra
description: Rules for the terraform manifests under infrastructure/. Use when adding, changing or reviewing any cloud resource, provider, variable or CI step that runs terraform.
---

# Infrastructure (Terraform 1.17.3)

## Version

- Use Terraform **1.17.3** exactly. `.terraform-version` pins it and the root module declares `required_version = "= 1.17.3"`.
- If the local `terraform version` differs, say so and stop before any plan; formatting and validation may still be run. Do not edit the pin to match the local binary.
- Pin every provider in `required_providers` with a `~>` constraint and commit `.terraform.lock.hcl`.
- Use Terraform, not OpenTofu, Pulumi, CDK or the AWS console.

## What may be run

| Command | Allowed |
|---|---|
| `fmt`, `validate`, `init -backend=false` | yes |
| `plan`, `init` against the real backend | only after the user approves |
| `apply`, `destroy`, `import`, `state`, `taint` | never; the user runs these |

## Layout

```
infrastructure/
├── versions.tf     terraform and provider version constraints
├── providers.tf    provider configuration
├── variables.tf    inputs, each with type and description
├── outputs.tf
└── <area>.tf       one file per area: extraction.tf, vault.tf, api.tf, dns.tf, db.tf
```

Start flat. Extract a module only when the same resources are needed twice.

## Rules

- The README "Architecture" section defines the resources: the S3 bucket and keys, the SQS queue fed by S3 notifications, the merger and api Lambdas, API Gateway, Cloudflare DNS, the Neon Postgres 19 database. Names and URIs must match the README. If one cannot (for example, a name the cloud provider rejects), stop and ask the user, then update the README.
- No secrets in `.tf`, `.tfvars` or outputs. Mark sensitive variables and outputs `sensitive = true`. Never read state files.
- IAM policies are least-privilege: named actions on named resources, no `*` actions, and no `*` resources unless the API offers nothing narrower.
- Tag every taggable resource through the provider's `default_tags`.
- S3 buckets: versioning on (the README relies on it), public access blocked, encryption on.
- The vault has no lock. The merger writes it with an S3 conditional write (`If-Match` on the ETag it read) and fails on `412`, so its IAM policy needs only get and put on the vault object, with no tagging actions. The SQS queue must redeliver failed messages: set the visibility timeout above the merger's timeout and attach a dead-letter queue.
- Use `for_each` over `count` for collections, e.g. one schedule per source.
- No `local-exec` or `remote-exec` provisioners and no `null_resource` workarounds.
- Lambda artefacts are built outside Terraform; Terraform only references the built file and its hash.
- The state backend and the provider list are open decisions in `AGENTS.md`: confirm with the user before writing them.

## Done means

Formatting check (`terraform fmt -check -recursive`) and validation (`terraform init -backend=false`, then `terraform validate`) pass in `infrastructure/`, and the `terraform-reviewer` subagent has reviewed the change.

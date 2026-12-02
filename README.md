<!-- Generated from private documentation source. Do not edit directly. Source SHA256: 8a0842c2626037cbb62c78ecb30acff29aab8aec19109157aec5747cb9733583 -->

# CT Calc

Look up drinking water disinfection CT values from the published EPA tables. Use the [web calculator](https://app.ctcalc.com/) or run the command-line client. The CLI uses the calculation API over HTTPS and requires no account or API key.

## Install

Download the archive for your operating system from [GitHub Releases](https://github.com/nicodes/ctcalc/releases). Extract it and put `ctcalc` (or `ctcalc.exe` on Windows) on your PATH.

## Use the CLI

```sh
ctcalc options
ctcalc calculate --disinfectant free_chlorine --pathogen giardia --temperature 10 --log 3 --residual 1 --ph 7
```

Use °C for temperature and mg/L for residual. Free chlorine and Giardia require residual and pH. Results are in mg·min/L. Add `--json` to either command for the versioned API response. API errors return exit status 1. `ctcalc calculate --help` lists the inputs.

The default API base is `https://app.ctcalc.com/api`. Use `--api` or `CTCALC_API_URL` for another HTTPS base or a loopback HTTP fixture. `GET /v1/options` lists supported combinations, input ranges, and inactivation levels. `POST /v1/calculate` accepts JSON fields `disinfectant`, `pathogen`, `temperature`, `inactivationLog`, and optional `concentration` and `ph`. Both return a versioned response with `v`, `ok`, and either `result` or `error`.

See [Quickstart](https://www.ctcalc.com/start/) and [Docs](https://www.ctcalc.com/docs/) for examples and source tables.

## Develop

Install [mise](https://mise.jdx.dev/). Run `mise run setup`, `mise run build`, and `mise run test`. `mise run help` lists the implemented tasks. Tests run the client against a loopback HTTP fixture.

The public site publishes directly from `main:/docs` using GitHub Pages.

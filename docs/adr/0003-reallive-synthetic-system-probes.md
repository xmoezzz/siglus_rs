# ADR 0003 — Synthetic RealLive disc and computer probes

- Status: Accepted
- Date: 2026-12-21
- Scope: RealLive OS module (1:5), including RealLiveMax
- Implementation: Script dispatch in [modules/mod.rs](../../crates/reallive/src/modules/mod.rs), covered by [scene_state](../../crates/reallive/tests/scene_state.rs)

## Context

A portable player may have neither an optical drive nor a stable machine
identifier. Scripts can compare a previously stored value across sessions.
Collecting device identifiers would expose host information to scripts.

## Decision

Expose two deterministic synthetic values through the VM store register.

| Command | Result |
| --- | --- |
| 1:5:114 DUMMYCHECK_DISC(file, key, code) | 1 (present) |
| 1:5:120 GET_COMPUTER_ID | 1 (shared synthetic ID) |

Neither command opens a path, enumerates devices, obtains a host identifier,
uses the network or writes a persistent identifier. The policy applies on all
hosts and does not change dispatch for any other OS command.

## Consequences

Moving a game between hosts preserves these values. Scripts cannot distinguish
machines or establish actual media presence. These results are unsuitable for
authentication or authorization. A value imported from another player can
differ. No native disc reader or hardware identity service is implied.

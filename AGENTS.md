- никогда не запускай dev сервер. никогда не делай deploy. никогда не делай git commit

Run Rust checks from `src-tauri` using the Cargo target directory configured in `src-tauri/.cargo/config.toml` (`R:/pm`, the RAM disk). Keep Cargo build artifacts on the RAM disk. If the sandbox denies access to `R:`, retry the same command with sandbox escalation. If access is still unavailable, report the blocker and do not redirect the build to the SSD.

```powershell
Set-Location src-tauri
cargo check --locked
```

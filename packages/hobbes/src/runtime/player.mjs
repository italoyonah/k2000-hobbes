import { execFileSync, spawn } from "node:child_process";
import { runtimeError } from "./errors.mjs";

function hasCommand(cmd) {
  try {
    const checker = process.platform === "win32" ? "where" : "which";
    execFileSync(checker, [cmd], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

export function detectAudioPlayer(volume = 1.0) {
  const vol = Math.max(0, Math.min(2, Number.isFinite(volume) ? volume : 1.0));
  if (process.platform === "darwin") {
    if (hasCommand("afplay")) {
      return {
        name: "afplay",
        buildArgs: (wavPath) => ["-v", String(vol), wavPath],
        command: "afplay",
      };
    }
  } else if (process.platform === "linux") {
    if (hasCommand("pw-play")) {
      return {
        name: "pw-play",
        command: "pw-play",
        buildArgs: (wavPath) => ["--volume", String(vol), wavPath],
      };
    }
    if (hasCommand("paplay")) {
      return {
        name: "paplay",
        command: "paplay",
        buildArgs: (wavPath) => ["--volume", String(Math.round(vol * 65536)), wavPath],
      };
    }
    if (hasCommand("aplay")) {
      return {
        name: "aplay",
        command: "aplay",
        buildArgs: (wavPath) => ["-q", wavPath],
      };
    }
    if (hasCommand("ffplay")) {
      return {
        name: "ffplay",
        command: "ffplay",
        buildArgs: (wavPath) => ["-nodisp", "-autoexit", "-loglevel", "quiet", wavPath],
      };
    }
  } else if (process.platform === "win32") {
    if (hasCommand("powershell.exe")) {
      return {
        name: "powershell",
        command: "powershell.exe",
        buildArgs: (wavPath) => [
          "-NoProfile",
          "-NonInteractive",
          "-Command",
          "& { $p = New-Object System.Media.SoundPlayer $args[0]; $p.PlaySync() }",
          wavPath,
        ],
      };
    }
    if (hasCommand("ffplay")) {
      return {
        name: "ffplay",
        command: "ffplay",
        buildArgs: (wavPath) => ["-nodisp", "-autoexit", "-loglevel", "quiet", wavPath],
      };
    }
  }

  throw runtimeError(
    "E_AUDIO_PLAYER_MISSING",
    `No supported OS audio player found on ${process.platform}.`,
    {
      hint: "Use `hobbes render <file> -o out.wav` in headless environments, or install afplay/pw-play/paplay/aplay/ffplay.",
    },
  );
}

export function spawnWavPlayback(wavPath, { volume = 1.0 } = {}) {
  const player = detectAudioPlayer(volume);
  const child = spawn(player.command, player.buildArgs(wavPath), {
    stdio: ["ignore", "ignore", "pipe"],
  });
  let killed = false;
  const done = new Promise((resolve, reject) => {
    let stderr = "";
    child.stderr?.on("data", (d) => {
      stderr += d.toString("utf8");
    });
    child.on("error", (err) => reject(runtimeError("E_AUDIO_PLAYER_MISSING", err.message)));
    child.on("exit", (code, signal) => {
      if (killed || code === 0 || signal === "SIGTERM" || signal === "SIGINT") {
        resolve({ code, signal, player: player.name });
      } else {
        reject(
          runtimeError(
            "E_AUDIO_PLAYER_MISSING",
            `${player.name} exited with code ${code}: ${stderr.trim()}`,
          ),
        );
      }
    });
  });

  const stop = () => {
    if (killed) return;
    killed = true;
    try {
      child.kill("SIGTERM");
    } catch {}
    setTimeout(() => {
      try {
        if (child.exitCode === null) child.kill("SIGKILL");
      } catch {}
    }, 200).unref();
  };

  return { player: player.name, child, done, stop };
}

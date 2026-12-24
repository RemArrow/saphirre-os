# Programs that people install for themselves (pipx, uv, npm -g, cargo) are found without any setup.
for d in "$HOME/.cargo/bin" "$HOME/.local/bin"; do
  case ":$PATH:" in
    *:"$d":*) ;;
    *) PATH="$d:$PATH" ;;
  esac
done
unset d
export PATH

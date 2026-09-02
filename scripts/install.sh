#!/bin/bash
set -euo pipefail

# X-ADOX Automated Installation Script

# The script may be invoked from `scripts/`, so resolve the repository root
# instead of assuming the caller's working directory.
repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"

echo "--- X-ADOX System Installation ---"

# Step 1: Build
echo "Building release binaries..."
cargo build --release -p x-adox-gui -p x-adox-cli

for binary in target/release/x-adox-gui target/release/x-adox-cli; do
    if [[ ! -x "$binary" ]]; then
        echo "ERROR: expected release binary was not produced: $binary" >&2
        exit 1
    fi
done

# Step 2: Install Binaries
echo "Installing binaries to /usr/local/bin/..."
sudo install -m 0755 target/release/x-adox-gui /usr/local/bin/x-adox-gui
sudo install -m 0755 target/release/x-adox-cli /usr/local/bin/x-adox-cli

# Step 3: Desktop Integration
echo "Installing desktop entry..."
sudo install -m 0644 crates/x-adox-gui/assets/xam-addon-oxide.desktop /usr/share/applications/x-adox.desktop

# Step 4: Icons
echo "Installing icons..."
sudo mkdir -p /usr/share/icons/hicolor/512x512/apps
sudo install -m 0644 assets/packaging/icon_512.png /usr/share/icons/hicolor/512x512/apps/x-adox-gui.png
sudo mkdir -p /usr/share/icons/hicolor/256x256/apps
icon_256=$(mktemp --suffix=.png)
trap 'rm -f "$icon_256"' EXIT
magick assets/packaging/icon_512.png -resize 256x256 "$icon_256"
sudo install -m 0644 "$icon_256" /usr/share/icons/hicolor/256x256/apps/x-adox-gui.png

echo "----------------------------------"
echo "Installation Complete!"
echo "You can now launch X-ADOX from your application menu or run 'x-adox-gui'."

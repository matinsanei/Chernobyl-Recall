# Chornobyl: Recall Launcher

A modern Electron-based launcher for the Chornobyl: Recall Battle Royale mod.

## Features

- 🎨 Modern glass-effect UI with Stalker theme
- ⚡ Smooth animations and transitions
- 🖥️ Frameless window with custom controls
- ⚙️ Comprehensive settings management
- 🎮 Server browser with filtering
- 📊 Real-time server statistics
- 🔒 Mock anticheat integration
- 🌨️ Atmospheric snow effect

## Getting Started

### Prerequisites
- Node.js 18+ and npm
- Electron 28+

### Installation

1. Navigate to the launcher directory:
```bash
cd Launcher-AntiCheat/Launcher/ui
```

2. Install dependencies:
```bash
npm install
```

3. Start the launcher:
```bash
npm start
```

### Development Mode
```bash
npm run dev
```

## Project Structure

```
ui/
├── main.js              # Electron main process
├── preload.js           # Preload script for secure IPC
├── index.html          # Main UI interface
├── styles.css          # Main stylesheet
├── app.js              # Frontend JavaScript
├── splash.html         # Loading splash screen
├── main.html          # Entry point with splash
├── about.html         # About dialog
├── assets/            # Images, fonts, icons
└── package.json       # Dependencies and scripts
```

## Key Components

### 1. Main Process (`main.js`)
- Window creation and management
- IPC handlers for window controls
- Settings persistence
- Game launch integration
- Single instance lock

### 2. Preload Script (`preload.js`)
- Secure IPC bridge between main and renderer
- Exposes safe APIs to renderer
- Mock bridge for development

### 3. Renderer Process (`app.js`)
- Modal management system
- UI event handling
- Server browser logic
- Settings UI interactions

## IPC Communication

### Window Controls
```javascript
// Renderer → Main
window.electronAPI.window.minimize()
window.electronAPI.window.maximize()
window.electronAPI.window.close()
```

### Settings Management
```javascript
// Load settings
const settings = await window.electronAPI.loadSettings()

// Save settings
await window.electronAPI.saveSettings(settings)
```

### Game Launch
```javascript
// Launch game
window.electronAPI.launchGame(gameData)

// Listen for status
window.electronAPI.onGameLaunchStatus((data) => {
  console.log('Game launch status:', data)
})
```

## UI Features

### Modal System
- Smooth fade animations
- ESC key support
- Backdrop click to close
- Focus trapping for accessibility

### Server Browser
- Real-time filtering (region, zone, players)
- Visual player count indicators
- Ping status with color coding
- Live statistics

### Settings Panel
- Network configuration
- Graphics optimization
- Anticheat settings
- Game directory management

## Development

### Building
```bash
# Windows
npm run build:win

# Linux
npm run build:linux

# macOS
npm run build:mac
```

### Distribution
The launcher uses `electron-builder` for creating distributable packages:
- Windows: NSIS installer
- Linux: AppImage
- macOS: DMG

## Mock Data

For development, the launcher uses mock data:
- Mock server list with EU/NA regions
- Simulated game directory detection
- Mock anticheat status
- Simulated network responses

## Integration Points

To integrate with the actual game backend, update:

1. **Game Launch**: Implement actual game launching in `main.js`
2. **Server Discovery**: Replace mock server list with real API calls
3. **Anticheat**: Integrate with actual kernel driver
4. **Settings**: Connect to real configuration files

## Styling

The UI uses a custom CSS framework with:
- Glass morphism effects
- Stalker-themed color palette (`--purple: #7303F7`)
- Space Grotesk and Unbounded fonts
- Custom scrollbars and form controls

## Performance

- Snow effect optimized for <1% CPU usage
- Background slideshow with efficient transitions
- Lazy loading for server browser
- Efficient modal animations

## Security

- Context isolation enabled
- Node integration disabled
- Secure IPC communication
- Input validation for all user data

## License

GPL-3.0 - See project LICENSE for details.

## Contributing

1. Follow the AGENTS.md guidelines
2. Maintain zero-hallucination policy for game symbols
3. Use C++20 standards for backend integration
4. Test all changes with `npm run dev`
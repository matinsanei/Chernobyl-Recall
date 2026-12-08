const { contextBridge, ipcRenderer } = require('electron');

const ALLOWED_WINDOW_ACTIONS = new Set(['minimize', 'maximize', 'close']);

function sendWindowControl(action) {
  if (typeof action === 'string' && ALLOWED_WINDOW_ACTIONS.has(action)) {
    ipcRenderer.send('window-control', action);
  }
}

// Expose protected methods that allow the renderer process to use
// the ipcRenderer without exposing the entire object
contextBridge.exposeInMainWorld('electronAPI', {
  // Window control
  windowControl: (action) => sendWindowControl(action),

  // Game launch
  launchGame: (gameData) => ipcRenderer.send('launch-game', gameData),
  onGameLaunchStatus: (callback) => {
    if (typeof callback !== 'function') return () => {};
    const listener = (event, data) => callback(data);
    ipcRenderer.on('game-launch-status', listener);
    return () => ipcRenderer.removeListener('game-launch-status', listener);
  },

  // Settings
  loadSettings: () => ipcRenderer.invoke('load-settings'),
  saveSettings: (settings) => ipcRenderer.invoke('save-settings', settings),

  // Game directory verification
  verifyGameDirectory: (directory) => ipcRenderer.invoke('verify-game-directory', directory),

  // Provide window controls to UI
  window: {
    minimize: () => sendWindowControl('minimize'),
    maximize: () => sendWindowControl('maximize'),
    close: () => sendWindowControl('close')
  }
});

// Expose a safe bridge for the UI
contextBridge.exposeInMainWorld('electronWindow', {
  control: (action) => sendWindowControl(action)
});

// For WebView compatibility
contextBridge.exposeInMainWorld('chrome', {
  webview: {
    postMessage: (message) => {
      try {
        const data = typeof message === 'string' ? JSON.parse(message) : message;
        if (data && typeof data.command === 'string' && data.command.startsWith('window_')) {
          const action = data.command.replace('window_', '');
          sendWindowControl(action);
        }
      } catch (error) {
        console.warn('Failed to parse webview message:', error);
      }
    }
  }
});

// Mock game bridge for development
contextBridge.exposeInMainWorld('mockBridge', {
  send: (payload) => {
    console.log('Mock bridge received:', payload);
    
    // Simulate responses
    setTimeout(() => {
      if (payload.command === 'get_status') {
        window.dispatchEvent(new MessageEvent('message', {
          data: JSON.stringify({
            type: 'status',
            found: true,
            rootDir: 'C:\\Program Files\\S.T.A.L.K.E.R. 2\\'
          })
        }));
      } else if (payload.command === 'refresh_servers') {
        window.dispatchEvent(new MessageEvent('message', {
          data: JSON.stringify({
            type: 'server_list',
            servers: [
              { name: '[EU-Central] Pripyat Hardcore #01', ip: '127.0.0.1', port: 7777, zone: 'Pripyat', players: 74, maxPlayers: 100, tickRate: 60, pingMs: 24 },
              { name: '[EU-West] Duga Radar Squads #02', ip: '127.0.0.1', port: 7778, zone: 'Duga Radar', players: 58, maxPlayers: 100, tickRate: 60, pingMs: 31 },
              { name: '[NA-East] Yanov Winter #03', ip: '127.0.0.1', port: 7779, zone: 'Yanov Station', players: 41, maxPlayers: 100, tickRate: 60, pingMs: 48 },
            ]
          })
        }));
      }
    }, 300);
  }
});
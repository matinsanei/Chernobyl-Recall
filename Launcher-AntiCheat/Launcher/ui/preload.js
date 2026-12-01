const { contextBridge, ipcRenderer } = require('electron');

// Expose protected methods that allow the renderer process to use
// the ipcRenderer without exposing the entire object
contextBridge.exposeInMainWorld('electronAPI', {
  // Window control
  windowControl: (action) => ipcRenderer.send('window-control', action),
  
  // Game launch
  launchGame: (gameData) => ipcRenderer.send('launch-game', gameData),
  onGameLaunchStatus: (callback) => ipcRenderer.on('game-launch-status', (event, data) => callback(data)),
  
  // Settings
  loadSettings: () => ipcRenderer.invoke('load-settings'),
  saveSettings: (settings) => ipcRenderer.invoke('save-settings', settings),
  
  // Game directory verification
  verifyGameDirectory: (directory) => ipcRenderer.invoke('verify-game-directory', directory),
  
  // Provide window controls to UI
  window: {
    minimize: () => ipcRenderer.send('window-control', 'minimize'),
    maximize: () => ipcRenderer.send('window-control', 'maximize'),
    close: () => ipcRenderer.send('window-control', 'close')
  }
});

// Expose a safe bridge for the UI
contextBridge.exposeInMainWorld('electronWindow', {
  control: (action) => ipcRenderer.send('window-control', action)
});

// For WebView compatibility
contextBridge.exposeInMainWorld('chrome', {
  webview: {
    postMessage: (message) => {
      try {
        const data = JSON.parse(message);
        if (data.command && data.command.startsWith('window_')) {
          const action = data.command.replace('window_', '');
          ipcRenderer.send('window-control', action);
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
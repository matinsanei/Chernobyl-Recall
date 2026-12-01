const { app, BrowserWindow, ipcMain, Menu, shell } = require('electron');
const path = require('path');
const fs = require('fs');

let mainWindow;

function createWindow() {
  // Create the browser window
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 720,
    minWidth: 1024,
    minHeight: 576,
    frame: false,
    titleBarStyle: 'hidden',
    titleBarOverlay: {
      color: '#09090D',
      symbolColor: '#FFFFFF',
      height: 32
    },
    icon: path.join(__dirname, 'assets', 'icon.png'),
    webPreferences: {
      nodeIntegration: false,
      contextIsolation: true,
      nodeIntegrationInSubFrames: true,
      preload: path.join(__dirname, 'preload.js'),
      webSecurity: true,
      allowRunningInsecureContent: false
    },
    backgroundColor: '#09090D',
    show: false
  });

  // Load the main HTML file
  mainWindow.loadFile('main.html');

  // Show window when ready
  mainWindow.once('ready-to-show', () => {
    mainWindow.show();
  });

  // Open DevTools in development
  if (process.env.NODE_ENV === 'development') {
    mainWindow.webContents.openDevTools({ mode: 'detach' });
  }

  // Handle window closed
  mainWindow.on('closed', () => {
    mainWindow = null;
  });

  // Set application menu
  createApplicationMenu();
}

function createApplicationMenu() {
  const template = [
    {
      label: 'File',
      submenu: [
        {
          label: 'Exit',
          accelerator: 'CmdOrCtrl+Q',
          click: () => app.quit()
        }
      ]
    },
    {
      label: 'View',
      submenu: [
        {
          label: 'Reload',
          accelerator: 'CmdOrCtrl+R',
          click: () => mainWindow.reload()
        },
        {
          label: 'Toggle Developer Tools',
          accelerator: process.platform === 'darwin' ? 'Alt+Command+I' : 'Ctrl+Shift+I',
          click: () => mainWindow.webContents.toggleDevTools()
        },
        { type: 'separator' },
        {
          label: 'Toggle Full Screen',
          accelerator: process.platform === 'darwin' ? 'Ctrl+Command+F' : 'F11',
          click: () => mainWindow.setFullScreen(!mainWindow.isFullScreen())
        }
      ]
    },
    {
      label: 'Help',
      submenu: [
        {
          label: 'Documentation',
          click: () => shell.openExternal('https://github.com/Chornobyl-Recall/docs')
        },
        { type: 'separator' },
        {
          label: 'About Chornobyl: Recall',
          click: () => {
            const aboutWindow = new BrowserWindow({
              width: 400,
              height: 300,
              parent: mainWindow,
              modal: true,
              frame: false,
              resizable: false,
              webPreferences: {
                nodeIntegration: false,
                contextIsolation: true
              }
            });
            aboutWindow.loadFile('about.html');
          }
        }
      ]
    }
  ];

  const menu = Menu.buildFromTemplate(template);
  Menu.setApplicationMenu(menu);
}

// Handle window control events from renderer
ipcMain.on('window-control', (event, action) => {
  if (!mainWindow) return;

  switch (action) {
    case 'minimize':
      mainWindow.minimize();
      break;
    case 'maximize':
      if (mainWindow.isMaximized()) {
        mainWindow.unmaximize();
      } else {
        mainWindow.maximize();
      }
      break;
    case 'close':
      mainWindow.close();
      break;
  }
});

// Handle game launch requests
ipcMain.on('launch-game', async (event, gameData) => {
  try {
    console.log('Launching game with data:', gameData);
    
    // Here you would integrate with your actual game launching logic
    // For now, just send back a success response
    event.reply('game-launch-status', {
      success: true,
      message: 'Game launch initiated'
    });
  } catch (error) {
    event.reply('game-launch-status', {
      success: false,
      message: `Failed to launch game: ${error.message}`
    });
  }
});

// Handle game directory verification
ipcMain.handle('verify-game-directory', async (event, directory) => {
  try {
    const exists = fs.existsSync(directory);
    if (!exists) {
      return { valid: false, error: 'Directory does not exist' };
    }

    // Check for common S.T.A.L.K.E.R. 2 files
    const requiredFiles = [
      'Stalker2.exe',
      'Engine',
      'Content'
    ];

    const missingFiles = [];
    for (const file of requiredFiles) {
      const filePath = path.join(directory, file);
      if (!fs.existsSync(filePath)) {
        missingFiles.push(file);
      }
    }

    if (missingFiles.length > 0) {
      return { 
        valid: false, 
        error: `Missing required files: ${missingFiles.join(', ')}` 
      };
    }

    return { valid: true, directory };
  } catch (error) {
    return { valid: false, error: error.message };
  }
});

// Handle settings save/load
ipcMain.handle('load-settings', async () => {
  const settingsPath = path.join(app.getPath('userData'), 'settings.json');
  
  try {
    if (fs.existsSync(settingsPath)) {
      const data = fs.readFileSync(settingsPath, 'utf8');
      return JSON.parse(data);
    }
    return getDefaultSettings();
  } catch (error) {
    console.error('Error loading settings:', error);
    return getDefaultSettings();
  }
});

ipcMain.handle('save-settings', async (event, settings) => {
  const settingsPath = path.join(app.getPath('userData'), 'settings.json');
  
  try {
    fs.writeFileSync(settingsPath, JSON.stringify(settings, null, 2));
    return { success: true };
  } catch (error) {
    console.error('Error saving settings:', error);
    return { success: false, error: error.message };
  }
});

function getDefaultSettings() {
  return {
    network: {
      masterServer: '127.0.0.1:17770',
      bandwidth: 1024,
      timeout: 10000,
      udpHolePunching: true
    },
    graphics: {
      gameDirectory: '',
      lumenQuality: 'disabled',
      shadowQuality: 'medium',
      texturePool: 2048
    },
    anticheat: {
      mode: 'active',
      memoryScan: true,
      packetValidation: true,
      behavioralAnalysis: false
    },
    launcher: {
      stripLumenGI: true,
      autoVerifySHA256: true
    }
  };
}

// App lifecycle
app.whenReady().then(createWindow);

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') {
    app.quit();
  }
});

app.on('activate', () => {
  if (BrowserWindow.getAllWindows().length === 0) {
    createWindow();
  }
});

// Prevent multiple instances
const gotTheLock = app.requestSingleInstanceLock();

if (!gotTheLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    if (mainWindow) {
      if (mainWindow.isMinimized()) mainWindow.restore();
      mainWindow.focus();
    }
  });
}
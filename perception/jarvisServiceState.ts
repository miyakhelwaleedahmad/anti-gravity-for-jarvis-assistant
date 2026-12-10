import { isRedisAvailable } from '../memory/redisCache.js';
import { nodeBridge } from '../bridge/nodeBridge.js';
import axios from 'axios';
import { vectorHeaders } from '../memory/vectorAuth.js';

export interface JarvisServicesState {
  redis: 'online' | 'offline' | 'unknown';
  /** loading: the service answers but its embedding model is still loading. */
  vectorMemory: 'online' | 'loading' | 'offline' | 'unknown';
  nodeBridge: 'online' | 'offline' | 'unknown';
  stt: 'connected' | 'disconnected' | 'unknown';
  tts: 'connected' | 'disconnected' | 'unknown';
  wakeword: 'connected' | 'disconnected' | 'unknown';
  vision: 'connected' | 'disconnected' | 'unknown';
}

/**
 * Vector memory's state from its /liveness answer (memory/vectorMemory.py):
 * model ready = online, still loading = loading, failed or no answer = offline.
 */
export function vectorStatusFrom(body: unknown): 'online' | 'loading' | 'offline' {
  const b = body as { model_ready?: unknown; model_state?: unknown } | undefined;
  if (!b || typeof b !== 'object') return 'offline';
  if (b.model_ready === true || b.model_state === 'ready') return 'online';
  return b.model_state === 'loading' ? 'loading' : 'offline';
}

export async function getJarvisServiceState(): Promise<JarvisServicesState> {
  const readyClients = nodeBridge.getReadyClients() || [];
  
  // 1. Redis
  let redisStatus: 'online' | 'offline' | 'unknown' = 'offline';
  try {
    redisStatus = isRedisAvailable() ? 'online' : 'offline';
  } catch {
    redisStatus = 'unknown';
  }

  // 2. Vector Memory: /liveness answers while the model loads and says its state
  // (/stats answered 200 while loading, and no answer at all read as offline).
  let vectorMemoryStatus: JarvisServicesState['vectorMemory'] = 'offline';
  try {
    const res = await axios.get('http://127.0.0.1:8000/liveness', { timeout: 800, headers: vectorHeaders() });
    vectorMemoryStatus = vectorStatusFrom(res.status === 200 ? res.data : undefined);
  } catch {
    vectorMemoryStatus = 'offline';
  }

  // 3. NodeBridge health endpoint check
  let nodeBridgeStatus: 'online' | 'offline' | 'unknown' = 'offline';
  try {
    const res = await axios.get('http://127.0.0.1:9001/health', { timeout: 800 });
    if (res.status === 200) {
      nodeBridgeStatus = 'online';
    }
  } catch {
    nodeBridgeStatus = 'offline';
  }

  return {
    redis: redisStatus,
    vectorMemory: vectorMemoryStatus,
    nodeBridge: nodeBridgeStatus,
    stt: readyClients.includes('stt') ? 'connected' : 'disconnected',
    tts: readyClients.includes('tts') ? 'connected' : 'disconnected',
    wakeword: readyClients.includes('wakeword') ? 'connected' : 'disconnected',
    vision: readyClients.includes('vision') ? 'connected' : 'disconnected',
  };
}

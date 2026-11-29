#!/usr/bin/env node

/**
 * Supabase Keep-Alive Script
 * Prevents Supabase Free Tier project from being paused due to inactivity (7-day rule).
 * Performs:
 * 1. HTTP REST API & Auth API Gateway Ping
 * 2. PostgreSQL Direct Query (SELECT 1)
 */

import { execSync } from 'child_process';
import https from 'https';

const SUPABASE_PROJECT_REF = 'huffnbkbuxugexhbptcm';
const SUPABASE_URL = process.env.SUPABASE_URL || `https://${SUPABASE_PROJECT_REF}.supabase.co`;
const DATABASE_URL = process.env.DATABASE_URL ||
  'postgres://postgres.huffnbkbuxugexhbptcm:%40EtherealHRMS@aws-0-ap-northeast-1.pooler.supabase.com:5432/postgres';

console.log('====================================================');
console.log('  🚀 Ethereal HRMS - Supabase Keep-Alive Ping');
console.log(`  🕒 Timestamp: ${new Date().toISOString()}`);
console.log(`  🌐 Project URL: ${SUPABASE_URL}`);
console.log('====================================================\n');

async function pingEndpoint(url, name) {
  const start = Date.now();
  try {
    const res = await fetch(url, {
      method: 'GET',
      headers: {
        'User-Agent': 'EtherealHRMS-KeepAlive/1.0',
        ...(process.env.SUPABASE_ANON_KEY ? { 'apikey': process.env.SUPABASE_ANON_KEY } : {})
      }
    });
    const duration = Date.now() - start;
    console.log(`[HTTP Ping] ${name}: HTTP ${res.status} (${duration}ms) - Gateway Active ✅`);
    return true;
  } catch (err) {
    console.warn(`[HTTP Ping] ${name} Warning: ${err.message}`);
    return false;
  }
}

async function pingPostgres() {
  console.log('\n[PostgreSQL Ping] Attempting database connection...');
  
  // 1. Check if psql is available
  try {
    execSync('psql --version', { stdio: 'ignore' });
    console.log('[PostgreSQL Ping] Found psql CLI. Executing query...');
    const output = execSync(
      `psql "${DATABASE_URL}" -c "SELECT 1 as keepalive_ping, NOW() as current_time;"`,
      { encoding: 'utf-8', timeout: 15000 }
    );
    console.log('[PostgreSQL Ping] Result:\n' + output.trim());
    console.log('✅ PostgreSQL Keep-Alive via psql SUCCEEDED!');
    return true;
  } catch (e) {
    // psql not available or failed, try node-postgres
  }

  // 2. Try Node.js pg
  try {
    let pgModule;
    try {
      pgModule = await import('pg');
    } catch {
      // Check potential local cached path
      try {
        pgModule = await import('/tmp/pgtest/node_modules/pg/lib/index.js');
      } catch {
        throw new Error("Module 'pg' is not installed. In CI/runner, 'npm install --no-save pg' supplies this.");
      }
    }
    const { Client } = pgModule.default || pgModule;
    const client = new Client({
      connectionString: DATABASE_URL,
      ssl: { rejectUnauthorized: false }
    });
    await client.connect();
    const res = await client.query('SELECT 1 as keepalive_ping, NOW() as current_time, version();');
    console.log('✅ PostgreSQL Keep-Alive via pg SUCCEEDED!');
    console.log('[PostgreSQL Ping] DB Server Version:', res.rows[0].version?.split(' ')[0] || 'PostgreSQL');
    console.log('[PostgreSQL Ping] Server Time:', res.rows[0].current_time);
    await client.end();
    return true;
  } catch (err) {
    console.log(`[PostgreSQL Ping] Note: Direct SQL query via pg skipped or failed: ${err.message}`);
    return false;
  }
}

async function main() {
  console.log('1. Pinging Supabase HTTP Gateways:');
  const restOk = await pingEndpoint(`${SUPABASE_URL}/rest/v1/`, 'PostgREST Root');
  const authOk = await pingEndpoint(`${SUPABASE_URL}/auth/v1/health`, 'Auth Health');

  console.log('\n2. Executing Direct PostgreSQL Keep-Alive:');
  const pgOk = await pingPostgres();

  console.log('\n====================================================');
  if (restOk || authOk || pgOk) {
    console.log('🎉 Keep-Alive Run Completed: Supabase activity successfully registered!');
    console.log('   Your Supabase project will NOT be auto-paused.');
  } else {
    console.error('⚠️ Warning: All keep-alive attempts failed. Check credentials and network.');
    process.exitCode = 1;
  }
  console.log('====================================================');
}

main().catch(err => {
  console.error('Fatal error in keepalive script:', err);
  process.exit(1);
});

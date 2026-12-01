use chrono::Utc;
use futures::StreamExt;
use rskafka::client::{
    consumer::{StartOffset, StreamConsumerBuilder},
    partition::{Compression, PartitionClient, UnknownTopicHandling},
    Client, ClientBuilder,
};
use rskafka::record::Record;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct KafkaBus {
    brokers: Vec<String>,
    client: Arc<RwLock<Option<Arc<Client>>>>,
}

impl KafkaBus {
    pub fn from_env() -> Self {
        let brokers_env = std::env::var("KAFKA_BROKERS")
            .unwrap_or_else(|_| "redpanda:9092".to_string());
        let brokers = brokers_env
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Self {
            brokers,
            client: Arc::new(RwLock::new(None)),
        }
    }

    async fn get_client(&self) -> Option<Arc<Client>> {
        {
            let guard = self.client.read().await;
            if let Some(c) = guard.as_ref() {
                return Some(c.clone());
            }
        }
        let mut guard = self.client.write().await;
        if let Some(c) = guard.as_ref() {
            return Some(c.clone());
        }
        match ClientBuilder::new(self.brokers.clone()).build().await {
            Ok(c) => {
                let arc = Arc::new(c);
                *guard = Some(arc.clone());
                tracing::info!("Connected to Kafka/Redpanda brokers: {:?}", self.brokers);
                Some(arc)
            }
            Err(err) => {
                tracing::warn!("Kafka/Redpanda connection failed: {}", err);
                None
            }
        }
    }

    async fn ensure_topic_and_partition(
        &self,
        client: &Client,
        topic: &str,
    ) -> Option<Arc<PartitionClient>> {
        match client
            .partition_client(topic, 0, UnknownTopicHandling::Retry)
            .await
        {
            Ok(pc) => Some(Arc::new(pc)),
            Err(_) => {
                if let Ok(ctrl) = client.controller_client() {
                    let _ = ctrl.create_topic(topic, 1, 1, 5_000).await;
                }
                client
                    .partition_client(topic, 0, UnknownTopicHandling::Retry)
                    .await
                    .ok()
                    .map(Arc::new)
            }
        }
    }

    pub async fn publish<T: Serialize>(&self, topic: &str, key: &str, payload: &T) {
        let Ok(bytes) = serde_json::to_vec(payload) else {
            return;
        };
        let Some(client) = self.get_client().await else {
            return;
        };
        let Some(pc) = self.ensure_topic_and_partition(&client, topic).await else {
            tracing::warn!("Failed to open partition 0 for topic {}", topic);
            return;
        };
        let record = Record {
            key: Some(key.as_bytes().to_vec()),
            value: Some(bytes),
            headers: BTreeMap::new(),
            timestamp: Utc::now(),
        };
        if let Err(err) = pc.produce(vec![record], Compression::NoCompression).await {
            tracing::warn!("Failed to produce event to {}: {}", topic, err);
            // Reset cached client so next publish reconnects cleanly
            let mut guard = self.client.write().await;
            *guard = None;
        }
    }

    pub fn spawn_consumer<F, Fut>(&self, topic: &'static str, mut handler: F)
    where
        F: FnMut(Vec<u8>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send,
    {
        let bus = self.clone();
        tokio::spawn(async move {
            let mut next_offset: Option<i64> = None;
            loop {
                let Some(client) = bus.get_client().await else {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                };
                let Some(pc) = bus.ensure_topic_and_partition(&client, topic).await else {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                };

                let start = match next_offset {
                    Some(off) => StartOffset::At(off),
                    None => StartOffset::Earliest,
                };
                let mut stream = StreamConsumerBuilder::new(pc, start)
                    .with_max_wait_ms(1000)
                    .build();

                while let Some(item) = stream.next().await {
                    match item {
                        Ok((record_and_offset, _high_watermark)) => {
                            next_offset = Some(record_and_offset.offset + 1);
                            if let Some(val) = record_and_offset.record.value {
                                handler(val).await;
                            }
                        }
                        Err(err) => {
                            tracing::warn!("Kafka consumer error on {}: {}", topic, err);
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            break;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
}

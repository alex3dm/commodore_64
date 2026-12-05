//! Звуковой выход: кольцевой буфер и `cpal`-поток 48 кГц.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat, StreamConfig};

const CHANNELS: usize = 2;
/// 250 мс стерео: защита от неограниченного роста очереди.
const MAX_FRAMES: usize = 48_000 / 4;

/// Общий буфер между эмуляцией и аудиоколбэком.
#[derive(Clone)]
pub struct AudioQueue {
    samples: Arc<Mutex<VecDeque<f32>>>,
}

impl AudioQueue {
    pub fn new() -> Self {
        Self {
            samples: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// Добавляет моно-сэмплы, дублируя их в левый и правый каналы.
    pub fn push_mono(&self, samples: &[i16]) {
        let Ok(mut queue) = self.samples.lock() else {
            return;
        };
        for &sample in samples {
            let value = sample as f32 / 32768.0;
            queue.push_back(value);
            queue.push_back(value);
        }
        while queue.len() > MAX_FRAMES * CHANNELS {
            queue.pop_front();
        }
    }

    /// Заполняет выходной буфер; при нехватке данных или занятом мьютексе
    /// пишет тишину. Колбэк не должен ждать UI-поток.
    pub fn fill(&self, out: &mut [f32]) {
        let Ok(mut queue) = self.samples.try_lock() else {
            out.fill(0.0);
            return;
        };
        for slot in out.iter_mut() {
            *slot = queue.pop_front().unwrap_or(0.0);
        }
    }

    pub fn queued_frames(&self) -> usize {
        self.samples
            .lock()
            .map(|queue| queue.len() / CHANNELS)
            .unwrap_or(0)
    }
}

impl Default for AudioQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Живой `cpal`-поток. Поле `_stream` обязано жить, пока нужен звук.
pub struct AudioOutput {
    _stream: cpal::Stream,
    queue: AudioQueue,
}

impl AudioOutput {
    pub fn start() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("нет устройства вывода звука")?;

        let supported = device
            .supported_output_configs()
            .map_err(|error| format!("конфигурации вывода: {error}"))?
            .filter(|range| {
                range.sample_format() == SampleFormat::F32
                    && range.channels() == 2
                    && range.min_sample_rate() <= 48_000
                    && range.max_sample_rate() >= 48_000
            })
            .next()
            .ok_or("устройство не поддерживает f32 stereo 48 кГц")?;

        let mut config: StreamConfig = supported.with_sample_rate(48_000).config();
        config.buffer_size = BufferSize::Fixed(2_400); // 50 мс

        let queue = AudioQueue::new();
        let callback_queue = queue.clone();
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |data, _| callback_queue.fill(data),
                |error| eprintln!("ошибка аудиопотока: {error}"),
                None,
            )
            .map_err(|error| format!("создание аудиопотока: {error}"))?;

        // В cpal 0.18 поток создаётся приостановленным.
        stream
            .play()
            .map_err(|error| format!("запуск аудиопотока: {error}"))?;

        Ok(Self {
            _stream: stream,
            queue,
        })
    }

    pub fn queue(&self) -> &AudioQueue {
        &self.queue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::time::{Duration, Instant};

    #[test]
    fn fill_duplicates_mono_into_stereo() {
        let queue = AudioQueue::new();
        queue.push_mono(&[1000, -1000]);
        let mut out = [0.0; 4];
        queue.fill(&mut out);
        assert_eq!(
            out,
            [
                1000.0 / 32768.0,
                1000.0 / 32768.0,
                -1000.0 / 32768.0,
                -1000.0 / 32768.0
            ]
        );
    }

    #[test]
    fn underrun_fills_silence() {
        let queue = AudioQueue::new();
        let mut out = [1.0; 8];
        queue.fill(&mut out);
        assert_eq!(out, [0.0; 8]);
    }

    #[test]
    fn queue_is_capped() {
        let queue = AudioQueue::new();
        queue.push_mono(&vec![1000; 48_000 * 4]);
        assert!(queue.queued_frames() <= 48_000 / 4);
    }

    #[test]
    fn fill_does_not_block_on_locked_queue() {
        let queue = AudioQueue::new();
        queue.push_mono(&[1000]);

        let barrier = Arc::new(Barrier::new(2));
        let inner = queue.samples.clone();
        let worker_barrier = barrier.clone();
        let worker = std::thread::spawn(move || {
            let _guard = inner.lock().unwrap();
            worker_barrier.wait();
            std::thread::sleep(Duration::from_millis(100));
        });

        barrier.wait();
        let start = Instant::now();
        let mut out = [1.0; 2];
        queue.fill(&mut out);
        let elapsed = start.elapsed();
        worker.join().unwrap();

        assert!(
            elapsed < Duration::from_millis(20),
            "аудиоколбэк заблокировался на {elapsed:?}"
        );
        assert_eq!(out, [0.0; 2]);
    }
}

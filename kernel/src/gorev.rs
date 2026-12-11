//! Görev yürütücüsü: işbirlikçi (cooperative) çoklu görev, tek çekirdek.
//! Görevler `async` bloklarıdır; `await` noktalarında diğer görevlere sıra verirler.
//! Basit tasarım: her turda ağ yığını ilerletilir, bekleyen tüm görevler bir kez yoklanır, sonra bir
//! sonraki zamanlayıcı kesmesine kadar uyunur (10 ms). Uyandırıcı (waker) kullanılmaz.
//! Sınır: görevler arasında öncelik/adalet yok; bir görev `await` etmeden uzun süre çalışırsa diğerlerini bekletir.
use crate::kesme::{PIT_HZ, TIKLAR};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::Ordering;
use core::task::{Context, Poll, Waker};
use spin::Mutex;

type Gorev = Pin<Box<dyn Future<Output = ()>>>;

/// Yeni görev kuyruğu. Güvenlik: tek işlemcili, işbirlikçi çekirdek; görevler yalnızca bu çekirdekte
/// yoklanır, bu yüzden `Send` olmayan gelecekler (future) kuyruğa güvenle konabilir.
struct YeniKuyruk(Vec<Gorev>);
unsafe impl Send for YeniKuyruk {}
static YENI: Mutex<YeniKuyruk> = Mutex::new(YeniKuyruk(Vec::new()));

/// `f` en çok `ms` milisaniyede bitmezse bırakılır (düşürülür) ve None döner. Düşürülen gelecekteki kaynaklar
/// (ör. TCP akışı) kendi `Drop`'larıyla serbest bırakılır.
pub async fn zaman_asimi<F: Future>(ms: u64, f: F) -> Option<F::Output> {
    let bitis = simdi_ms() + ms;
    let mut f = core::pin::pin!(f);
    core::future::poll_fn(|cx| {
        if let Poll::Ready(v) = f.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        if simdi_ms() >= bitis {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}

/// Yeni bir görev başlatır (yürütücü çalışırken de çağrılabilir).
pub fn baslat(gelecek: impl Future<Output = ()> + 'static) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        YENI.lock().0.push(Box::pin(gelecek));
    });
}

pub fn calistir() -> ! {
    let mut baglam = Context::from_waker(Waker::noop());
    let mut gorevler: Vec<Gorev> = Vec::new();
    loop {
        crate::tcpip::yokla();
        x86_64::instructions::interrupts::without_interrupts(|| gorevler.append(&mut YENI.lock().0));
        let mut i = 0;
        while i < gorevler.len() {
            match gorevler[i].as_mut().poll(&mut baglam) {
                Poll::Ready(()) => {
                    drop(gorevler.swap_remove(i));
                }
                Poll::Pending => i += 1,
            }
        }
        x86_64::instructions::hlt();
    }
}

/// `ms` milisaniye bekler (zamanlayıcı çözünürlüğü: 10 ms).
pub fn uyku_ms(ms: u64) -> Uyku {
    let tik = (ms * PIT_HZ).div_ceil(1000).max(1);
    Uyku { bitis: TIKLAR.load(Ordering::Relaxed) + tik }
}

pub struct Uyku {
    bitis: u64,
}

impl Future for Uyku {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if TIKLAR.load(Ordering::Relaxed) >= self.bitis {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// Diğer görevlere bir tur sıra verir.
pub async fn sira_ver() {
    let mut verildi = false;
    core::future::poll_fn(|_| {
        if verildi {
            Poll::Ready(())
        } else {
            verildi = true;
            Poll::Pending
        }
    })
    .await
}

pub fn simdi_ms() -> u64 {
    TIKLAR.load(Ordering::Relaxed) * 1000 / PIT_HZ
}

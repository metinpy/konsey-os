# KonseyOS: yarın deneme kılavuzu

Bu bir **araştırma çekirdeği**dir. Denetlenmedi, gerçek donanımda hiç denenmedi, bugüne kadar yalnızca sanal makinede (QEMU) çalıştırıldı.
Gerçek anonimlik gerektiren bir iş için KULLANMA. Amaç: yarın gerçek makinelerde ne çalışıyor, ne çalışmıyor görmek.

## Hangi imaj, hangi makine

| Makine | İmaj | Beklenti |
|--------|------|----------|
| Fujitsu Lifebook E751 (eski BIOS, PS/2 klavye, Intel 82579LM ağ) | `konseyos-gui-bios.img` | En iyi aday: ekran, klavye, touchpad (PS/2 ise) ve ağ kartı için sürücü var. Ağın çalışması garanti DEĞİL. |
| HP OmniStudio X (UEFI, Core Ultra, Realtek 2.5GbE) | `konseyos-gui-uefi.img` | Ekran ve USB klavye/fare denenir. **Realtek ağ kartı ve Wi-Fi için sürücü YOK: bu makinede ağ/Tor çalışmaz.** |

Önce bir de tanılama imajını (`konseyos-tanilama-*.img`, daha önce gönderilmişti) çalıştırmak istersen: makinede ne olduğunu sayfa sayfa yazar.

## USB belleğe yazma (sen yap; ben yazmıyorum)

1. USB belleğin içindekiler silinecek. Önemli bir şey varsa yedekle.
2. **Rufus** aç, aygıt olarak USB belleği seç (dahili diski DEĞİL), "Önyükleme seçimi" için imajı seç, yazma kipi olarak **DD Görüntüsü**.
   Alternatif: **balenaEtcher**.
3. Bitince bellek Windows'ta bozuk/okunamaz görünebilir; normaldir, çıkar.

## Açma

- Lifebook: bilgisayarı aç, **F12** ile önyükleme menüsü, USB belleği seç. BIOS'ta "USB'den önyükleme" kapalıysa F2 ile aç.
- HP: **F9** (ya da Esc/F10) ile önyükleme menüsü, **UEFI: <bellek adı>**. **Secure Boot KAPALI** olmalı (imaj imzasız).

## İlk 5 dakikada ne görmelisin

1. Siyah/yeşil **açılış ekranı**: KonseyOS logosu ve ilerleme çubuğu (~birkaç saniye). Çubuk bir adımda uzun süre takılırsa o adımın adını yaz/fotoğrafla.
2. **Masaüstü**: üstte panel (logo, Tor/ağ/saat), ortada kabuk penceresi, altta düğmeler.
   Açılış sınamalarından biri başarısız olursa masaüstü AÇILMAZ; açılış günlüğü metin olarak ekrana basılır (fotoğrafla).
3. Fare çalışıyorsa bir ok görünür. **Sistem** düğmesine tıkla: CPU korumaları, USB, ağ kartı, PHY durumu yazılıdır. Bu pencereyi **fotoğrafla**.
4. Klavye: kabukta `yardim` yaz. Türkçe Q düzeni: ı, ğ, ü, ş, ö, ç tuşları kendi yerinde.
5. Ağ olan makinede (Lifebook): **Bağlan** düğmesi (ya da `baglan` yaz), ~1-2 dk bekle, panelde "Tor: bağlı" olmalı. Sonra **IP'm**: "Tor ağı: evet" görmelisin.
   Ağ yoksa panelde "Ağ: kablo yok" yazar; `ag` komutu STATUS/PHY satırlarını verir. **O iki satırı fotoğrafla.**

Pencereyi başlık çubuğundan sürükleyerek taşıyabilirsin. Tekerlek (varsa) geri kaydırır; PgUp/PgDn de kaydırır.

## Kapatma

**Kapat** düğmesi → onay → "Evet". Bilinen gizli veriler (yığın, anahtarlar, ekran, tuş tamponu) silinir ve cihaz kapanır.
Kapanmazsa güç düğmesine basılı tut. USB belleği ancak kapandıktan sonra çıkar.

## Bilinen eksikler (beklenen, hata sayma)

- Wi-Fi ve Realtek ağ kartı sürücüsü yok. İnternet için kablolu Intel (e1000 ailesi) gerekir.
- Sonradan takılan USB cihazlar çalışmaz (klavye ve fare açılışta takılı olmalı). Hub arkasındakiler yalnızca sanal makinede denendi; sorun olursa klavyeyi doğrudan bilgisayara takın.
- Tarayıcıda CSS desteği sınırlı; JavaScript varsayılan olarak kapalı (JS düğmesiyle açılır). Ses yalnızca MP4 videolarda çalar; mikrofon hiç kullanılmaz.
- Tek pencere; yeniden boyutlandırma yok. Çizim işlemci ile yapılır (GPU yok), 4K'da yavaş olabilir.
- Açılışlar arası kalıcı hiçbir şey yok (bilinçli: ağ/kimlik izi bırakmaz).

## Bir şey ters giderse bana ne göndermelisin

1. Ekranda ne varsa **fotoğraf** (özellikle metin kipine düştüyse tamamı; sayfa sayfa ise her sayfa).
2. Makinenin modeli ve hangi imajı kullandığın.
3. Mümkünse `acilis` komutunun çıktısı ve Sistem penceresi (ağ/USB satırları).
4. Hiçbir şey açılmadıysa: üretici logosundan sonra ne olduğu (siyah ekran mı, yeniden başlama mı, hata yazısı mı).

Gerçek donanımda ilk denemede bir şeylerin çalışmaması normaldir; fotoğraflar sürücü düzeltmesi için gereken tek veridir.

## Pencereler

- Alttaki dock'tan **Kabuk, Sistem, Yardım, Hakkında** pencereleri açılır; diğer simgeler komutu Kabuk penceresine yazar.
- Pencereyi başlığından sürükleyin, tıklayınca öne gelir.
- Sol üstteki **kırmızı** düğme kapatır, **sarı** küçültür (dock simgesine tıklayınca geri gelir). Gri düğmenin işlevi yok.
- Esc, odaktaki Sistem/Yardım/Hakkında penceresini kapatır. Klavye yalnızca Kabuk penceresi öndeyken kabuğa yazar.

## Tarayıcı

- Dock'taki **Tarayıcı** simgesiyle açılır. Önce **Bağlan** ile Tor'a bağlanın.
- Üstteki kutuya adres (`torproject.org`) ya da arama sözcüğü yazıp Enter'a basın; arama DuckDuckGo ile yapılır.
- Mavi bağlantılara tıklayın. **<** geri gider, yuvarlak ok sayfayı yeniler. Tekerlek, ok tuşları ve PgUp/PgDn kaydırır.
- Sayfalar sadeleştirilmiş biçimde gösterilir (bkz. "Sayfa görünümü ve JavaScript"); resimler varsayılan olarak kapalıdır. Metin kutusuna tıklayıp yazın, Enter ya da yeşil düğme gönderir (onay kutusu ve açılır liste yoktur). Kiril, Yunan ve Vietnamca görünür; Arapça, Gürcüce, Çince, Japonca, Korece "?" görünür.
- Yeni bir siteye ilk giriş yeni Tor devresi kurduğu için birkaç saniye, bazen daha uzun sürer; aynı siteye sonraki istekler 10 dakika boyunca aynı devreyi kullanır ve hızlanır.
- Adres kutusunun sağındaki **Resim** düğmesi resimleri açar (yeşil = açık). Yalnızca JPEG ve PNG, sayfa başına en çok 8 resim. Her resim ayrı bir istektir: üçüncü taraf sunucular isteğinizi görür (çerez gönderilmez). Emin değilseniz kapalı bırakın.
- **Yeni kimlik:** tarayıcıdaki düğme (ya da kabukta `yenikimlik`). Çerezleri, saklı Tor devrelerini, gezinti geçmişini, açık sayfayı ve inen videoyu bırakır; süren istekleri keser. Giriş rölesi aynı kalır. Siteye kendiniz giriş yaparsanız ya da aynı şeyleri yazarsanız yine tanınabilirsiniz.
- **Video (sesli):** `.mp4` bağlantısı ya da sayfadaki "[Video oynat]" satırı. Video inerken oynamaya başlar (dosya başlığı başta değilse inme bitince). Boşluk (ya da görüntüye tıklama): durdur, sürdür, baştan oynat. ← / → beş saniye geri/ileri sarar, ilerleme çubuğuna tıklamak o ana gider (henüz inmemiş yere atlanmaz). F tam ekran; F ya da Esc çıkar. Adres kutusuna tıklayınca bu tuşlar yazıya döner. Ses: AAC, tek ya da iki kanal, Intel HD Audio ses kartında (düzey: video sayfasında ↑/↓ ya da fare tekerleği, M susturur; yalnızca açık oturumda hatırlanır). Sınırlar: H.264 içeren MP4 (klasik ya da parçalı), en çok 1920x1080 ve 48 MB; YouTube gibi JavaScript isteyen oynatıcılar ve HLS/DASH akış listeleri çalışmaz. Tor yavaşsa oynatma indirmeyi bekler. Ağa çıkmadan denemek için adres kutusuna `konsey:video` ya da `konsey:video-akis` yazın.

## Lifebook'ta denemeden önce (önemli)

- **Intel AMT/ME'yi BIOS'tan kapatın** (varsa "AMT", "Intel ME", "vPro"). Bu iş makinelerinde yönetim işlemcisi ağ kartını işletim sisteminden bağımsız kullanabilir ve cihazın gerçek kimliğiyle görünebilir; KonseyOS bunu engelleyemez.
- Kabloyu açmadan önce takın. Ağ görünmezse Kabuk'ta `ag` yazın ve çıkan "Ağ kartı / PCH / PHY" satırlarının fotoğrafını gönderin.

## Fujitsu Lifebook E754

- **UEFI imajını** kullanın (`konseyos-gui-uefi.img`). Secure Boot kapalı olmalı.
- F12 ile USB bellekten açın; kablo takılı olsun.
- Dahili klavye ve dokunmatik yüzey PS/2 üzerinden çalışır. Wi-Fi sürücüsü yoktur.

## Tarayıcı penceresi

- `+` yeni sekme açar (en çok 6), sekmedeki `x` kapatır.
- Araç çubuğu: geri, ileri, yenile, ana sayfa, adres/arama kutusu, Yeni kimlik, Resim (resimler varsayılan kapalıdır).
- Sayfalar sadeleştirilmiş gösterilir: dış stil dosyaları ve JavaScript yoktur.

### Sayfa görünümü ve JavaScript

- Sitelerin stil dosyaları (renkler, gizli menüler, ortalama) Tor üzerinden indirilir. Kutu düzeni (yan yana sütunlar) yoktur; sayfa yukarıdan aşağıya akar.
- **JavaScript varsayılan olarak kapalıdır.** Adres çubuğunun sağındaki **JS** düğmesi açar ve sayfayı yeniden yükler. Mavi ise açıktır.
- Betikler sistemden yalıtılmış ayrı bir süreçte çalışır; ağa, dosyaya ve ekrana erişemez. Uzun süren betik durdurulur.
- JS açıkken tıklanabilir öğeler bağlantı gibi altı çizili görünür. Tıklayınca sayfa yeniden çalıştırılır (birkaç saniye sürebilir).
- Betikler yalnızca sayfanın kendi sitesinden veri çekebilir (yalnızca okuma; form gönderemez).
- Yan yana sütunlar (kartlar, tablo satırları) desteklenir; Resim açıkken sütunlar kullanılmaz.
- Sınırlar: kaydırdıkça yüklenen içerik, sürükleme, fare üzerine gelince açılan menüler ve karmaşık uygulama siteleri (YouTube, Gmail) çalışmaz.

#pragma once
#include <array>
#include <map>
#include "ui/gfx/geometry/point.h"
#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_native_library.h"
#include "base/timer/timer.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents_delegate.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_ui.h"
#include "ui/base/accelerators/accelerator.h"
#include "ui/views/controls/textfield/textfield_controller.h"
#include "ui/views/widget/widget_delegate.h"

namespace views {
class Label;
class WebView;
class LabelButton;
class BoxLayoutView;
}  // namespace views

namespace cirrio {
inline constexpr size_t kMaxTabs = 64;
class SiteIcon;
class Access {
 public:
  virtual bool IsGranted(content::RenderFrameHost*) const = 0;
  virtual void SetGrant(content::RenderFrameHost*) = 0;

 protected:
  virtual ~Access() = default;
};
struct Message;
class Window final : public views::TextfieldController,
                     public content::WebContentsDelegate,
                     public content::WebContentsObserver,
                     public ui::AcceleratorTarget {
 public:
  Window(content::BrowserContext* context,
         Access* access,
         base::RepeatingClosure close);
  ~Window() override;
  bool Start();
  bool CanNavigate(const GURL& url) const;
  base::FilePath DownloadDirectory() const;
  void TrackDownloads();
  void AskDownload(content::WebContents* page,
                   const GURL& url,
                   const base::FilePath& path,
                   base::OnceCallback<void(bool)> reply);

 private:
  void NewBlank();
  void Command(uint32_t op, uint64_t id = 0, std::string_view text = {});
  void Pick(uint64_t id);
  void Reopen();
  void NewTab(const GURL& url, uint64_t id);
  void AttachTab(std::unique_ptr<content::WebContents> page, uint64_t id);
  content::WebContents* AdoptLink(content::WebContents* source,
      std::unique_ptr<content::WebContents> page, const GURL& target,
      WindowOpenDisposition disposition, bool gesture);
  content::WebContents* AddNewContents(content::WebContents* source,
      std::unique_ptr<content::WebContents> page, const GURL& target,
      WindowOpenDisposition disposition, const blink::mojom::WindowFeatures&,
      bool gesture, bool* blocked) override;
  content::WebContents* OpenURLFromTab(content::WebContents* source,
      const content::OpenURLParams& params,
      base::OnceCallback<void(content::NavigationHandle&)> callback) override;
  void PrimaryMainFrameRenderProcessGone(base::TerminationStatus) override;
  void ShowPage(size_t index);
  void SaveSession();
  void RestoreSession();
  void ToggleBookmark();
  void ApplyEffect(const std::string& effect);
  void RefreshSettings();
  bool LeavePanel(const GURL& target);
  void Retire(std::unique_ptr<content::WebContents> page);
  void CloseContents(content::WebContents* source) override;
  void FinishRetiring(base::WeakPtr<content::WebContents> page);
  void DidFirstVisuallyNonEmptyPaint() override;
  void PrimaryPageChanged(content::Page& page) override;
  bool awaiting_panel_ = false;
  void Popup(bool list);
  void MenuAction(uint32_t command);
  void OpenMenu();
  void TabList();
  int find_id_ = -1;
  int tab_width_ = -1;
  void DidReceiveFindReply(int, int, const gfx::Rect&, int, bool) override;
  void FindNext();
  void FindPrevious();
  void SearchPage(bool forward);
  void EndSearch();
  void UpdateZoom(int delta);
  void CloseGroup(bool right);
  void ToggleFolder(uint64_t id);
  void DragTab(uint64_t id, gfx::Point point, bool drop);
  void PackFolders();
  void RefreshTabFolders();
  void ShowFind();
  uint32_t (*popup_)(Message*) = nullptr;
  raw_ptr<views::BoxLayoutView> find_row_ = nullptr;
  raw_ptr<views::Textfield> query_ = nullptr;
  raw_ptr<views::Label> matches_ = nullptr;
  raw_ptr<views::LabelButton> menu_button_ = nullptr;
  raw_ptr<views::LabelButton> list_button_ = nullptr;
  std::u16string last_query_;
  std::unique_ptr<content::WebContents> previous_panel_;
  uint64_t surface_epoch_ = 0;

  bool menu_open_ = false;
  void PageAction(content::WebUI* ui, const base::ListValue& args);
  std::string ReadPanel(uint32_t op, const std::string& action) const;
  void ToggleTheme(bool dark);
  void ApplyPageTheme(content::WebContents* page);
  void Select(content::WebContents* page);
  void CloseTab();
  void Go();
  void Back();
  void Forward();
  void Reload();
  void Sync();
  void RequestClose();
  void DrainForClose();
  void DetachForClose();
  void CommitClose();
  base::OneShotTimer close_deadline_;
  void Closing();
  void ShowAccess();
  bool grant_intent_ = false;
  void ShowProfile();
  void ProfileAction(uint32_t op);
  raw_ptr<views::BoxLayoutView> profile_row_ = nullptr;
  raw_ptr<views::Label> site_ = nullptr;
  raw_ptr<views::LabelButton> bookmark_ = nullptr;
  raw_ptr<views::LabelButton> password_ = nullptr;
  raw_ptr<views::LabelButton> forget_ = nullptr;
  bool (*profile_)(Message*) = nullptr;
  void Downloads();
  void Approve();
  void Dismiss();
  bool AcceleratorPressed(const ui::Accelerator&) override;
  bool CanHandleAccelerators() const override;
  bool HandleKeyEvent(views::Textfield*, const ui::KeyEvent&) override;
  void NavigationStateChanged(content::WebContents*,
                              content::InvalidateTypes) override;
  void CanDownload(const GURL&,
                   const std::string&,
                   base::OnceCallback<void(bool)>) override;

  struct Tab {
    uint64_t id;
    std::unique_ptr<content::WebContents> page;
    raw_ptr<views::LabelButton> label;
    raw_ptr<views::BoxLayoutView> group;
    raw_ptr<views::LabelButton> close;
    raw_ptr<views::LabelButton> chip;
    std::unique_ptr<SiteIcon> icons;
    int style = -1;
    int folder = 0;
    bool deferred_home = false;
    std::string deferred_url;
  };
  base::ScopedNativeLibrary library_;
  bool (*dispatch_)(Message*) = nullptr;
  raw_ptr<content::BrowserContext> context_;
  raw_ptr<Access> access_;
  content::WeakDocumentPtr shown_;
  content::WeakDocumentPtr granted_;
  raw_ptr<views::BoxLayoutView> prompt_ = nullptr;
  raw_ptr<views::Label> prompt_text_ = nullptr;
  raw_ptr<views::LabelButton> approve_ = nullptr;
  base::OnceCallback<void(bool)> download_;
  base::RepeatingClosure close_;
  views::WidgetDelegate delegate_;
  std::unique_ptr<views::Widget> widget_;
  raw_ptr<views::View> strip_ = nullptr;
  raw_ptr<views::Textfield> field_ = nullptr;
  raw_ptr<views::LabelButton> back_ = nullptr;
  raw_ptr<views::LabelButton> forward_ = nullptr;
  raw_ptr<views::LabelButton> go_ = nullptr;
  raw_ptr<views::LabelButton> plus_ = nullptr;
  raw_ptr<views::WebView> web_ = nullptr;
  raw_ptr<content::WebContents> active_ = nullptr;
  std::vector<Tab> tabs_;
  std::array<bool, kMaxTabs + 1> collapsed_ = {};
  uint64_t highlight_ = 0;
  std::vector<std::unique_ptr<content::WebContents>> retiring_;
  GURL home_url_{"chrome://cirrio/home"};
  size_t (*panel_)(uint32_t, const char*, size_t, char*, size_t) = nullptr;
  raw_ptr<views::BoxLayoutView> bar_ = nullptr;
  raw_ptr<views::BoxLayoutView> tab_row_ = nullptr;
  bool motion_ = true;
  int tab_style_ = 0;
  int tool_radius_ = 17;
  int palette_ = 0;
  int custom_accent_ = -1;
  bool outline_ = false;
  bool dark_ = false;
  bool https_only_ = true;
  bool restore_ = false;
  bool restoring_ = false;
  bool private_ = false;
  bool closing_ = false;
  base::FilePath folder_;
  base::RepeatingTimer upkeep_;
  std::map<std::string, std::string> tracked_;
  size_t pins_ = 0;
  std::string last_session_;
  base::WeakPtrFactory<Window> weak_{this};
};
}  // namespace cirrio

#pragma once
#include "base/functional/callback.h"
#include "content/public/browser/web_contents_delegate.h"
#include "ui/base/accelerators/accelerator.h"
#include "ui/views/controls/textfield/textfield_controller.h"
#include "ui/views/widget/widget_delegate.h"

namespace views {
class WebView;
class LabelButton;
class BoxLayoutView;
}  // namespace views

namespace cirrio {
class Window final : public views::TextfieldController,
                     public content::WebContentsDelegate,
                     public ui::AcceleratorTarget {
 public:
  Window(content::BrowserContext* context, base::RepeatingClosure close);
  ~Window() override;

 private:
  void NewBlank();
  void NewTab(const GURL& url);
  void Select(content::WebContents* page);
  void CloseTab();
  void Go();
  void Back();
  void Forward();
  void Reload();
  void Sync();
  void Closing();
  bool AcceleratorPressed(const ui::Accelerator&) override;
  bool CanHandleAccelerators() const override;
  bool HandleKeyEvent(views::Textfield*, const ui::KeyEvent&) override;
  void NavigationStateChanged(content::WebContents*,
                              content::InvalidateTypes) override;
  void CanDownload(const GURL&,
                   const std::string&,
                   base::OnceCallback<void(bool)>) override;

  struct Tab {
    std::unique_ptr<content::WebContents> page;
    raw_ptr<views::LabelButton> label;
  };
  raw_ptr<content::BrowserContext> context_;
  base::RepeatingClosure close_;
  views::WidgetDelegate delegate_;
  std::unique_ptr<views::Widget> widget_;
  raw_ptr<views::BoxLayoutView> strip_ = nullptr;
  raw_ptr<views::Textfield> field_ = nullptr;
  raw_ptr<views::LabelButton> back_ = nullptr;
  raw_ptr<views::LabelButton> forward_ = nullptr;
  raw_ptr<views::WebView> web_ = nullptr;
  raw_ptr<content::WebContents> active_ = nullptr;
  std::vector<Tab> tabs_;
};
}  // namespace cirrio
